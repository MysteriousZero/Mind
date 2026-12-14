use crate::db::query::CellValue;
use crate::db::schema::TableSchema;
use std::collections::HashSet;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InferredColumnType {
    Integer,
    Real,
    Text,
}

impl InferredColumnType {
    pub fn sql_type(self) -> &'static str {
        match self {
            Self::Integer => "INTEGER",
            Self::Real => "REAL",
            Self::Text => "TEXT",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ParsedCsv {
    pub has_header: bool,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

#[derive(Debug, Clone)]
pub struct CsvColumnMapping {
    pub csv_index: usize,
    pub target_name: String,
    pub sql_type: String,
}

pub fn detect_delimiter(text: &str, path: Option<&Path>) -> char {
    if path
        .and_then(|p| p.extension())
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("tsv"))
    {
        return '\t';
    }

    let sample = text.trim_start_matches('\u{FEFF}');
    let candidates = [',', '\t', ';', '|'];
    let mut best = ',';
    let mut best_score = 0usize;

    for &delim in &candidates {
        let mut counts = Vec::new();
        let mut current = 0usize;
        let mut in_quotes = false;
        let mut chars = sample.chars().peekable();

        while let Some(ch) = chars.next() {
            if in_quotes {
                if ch == '"' {
                    if chars.peek() == Some(&'"') {
                        chars.next();
                    } else {
                        in_quotes = false;
                    }
                }
            } else if ch == '"' {
                in_quotes = true;
            } else if ch == delim {
                current += 1;
            } else if ch == '\n' || ch == '\r' {
                if ch == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                counts.push(current);
                current = 0;
                if counts.len() >= 10 {
                    break;
                }
            }
        }
        if counts.len() < 10 && (current > 0 || !counts.is_empty()) {
            counts.push(current);
        }

        let Some(&first) = counts.first() else {
            continue;
        };
        if first == 0 {
            continue;
        }
        let consistent = counts.iter().all(|&c| c == first);
        let score = first * 10 + usize::from(consistent) * 100;
        if score > best_score {
            best_score = score;
            best = delim;
        }
    }

    best
}

pub fn parse_csv_str(input: &str, has_header: bool, delimiter: char) -> Result<ParsedCsv, String> {
    let content = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    let mut records = parse_records(content, delimiter)?;

    // Drop a single trailing empty record produced by EOF newline if present.
    if records
        .last()
        .is_some_and(|r| r.len() == 1 && r[0].is_empty())
        && content.ends_with(['\n', '\r'])
    {
        records.pop();
    }

    if records.is_empty() {
        return Err("CSV file is empty.".to_string());
    }

    let (headers, mut data_rows) = if has_header {
        let header_row = records.remove(0);
        if header_row.is_empty() {
            return Err("CSV header row has no columns.".to_string());
        }
        (sanitize_column_names(&header_row), records)
    } else {
        let col_count = records[0].len();
        if col_count == 0 {
            return Err("CSV first row has no columns.".to_string());
        }
        let generated = (1..=col_count).map(|idx| format!("col_{idx}")).collect();
        (generated, records)
    };

    let width = headers.len();
    let row_offset = if has_header { 2 } else { 1 };
    for (idx, row) in data_rows.iter_mut().enumerate() {
        if row.len() > width {
            return Err(format!(
                "Row {} has {} columns, expected at most {}.",
                idx + row_offset,
                row.len(),
                width
            ));
        }
        while row.len() < width {
            row.push(String::new());
        }
    }

    Ok(ParsedCsv {
        has_header,
        headers,
        rows: data_rows,
    })
}

fn parse_records(content: &str, delimiter: char) -> Result<Vec<Vec<String>>, String> {
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut at_field_start = true;
    let mut line_num = 1usize;
    let mut chars = content.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                if ch == '\n' {
                    line_num += 1;
                }
                field.push(ch);
            }
            continue;
        }

        if at_field_start && ch == '"' {
            in_quotes = true;
            at_field_start = false;
        } else if ch == delimiter {
            row.push(std::mem::take(&mut field));
            at_field_start = true;
        } else if ch == '\n' || ch == '\r' {
            if ch == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            row.push(std::mem::take(&mut field));
            records.push(std::mem::take(&mut row));
            line_num += 1;
            at_field_start = true;
        } else {
            field.push(ch);
            at_field_start = false;
        }
    }

    if in_quotes {
        return Err(format!("Unterminated quoted field near line {line_num}."));
    }

    if !field.is_empty() || !row.is_empty() || !at_field_start {
        row.push(field);
        records.push(row);
    }

    Ok(records)
}

pub fn sanitize_identifier(raw: &str, fallback: &str) -> String {
    let mut out = String::new();
    let mut last_was_underscore = false;

    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            last_was_underscore = false;
        } else if !last_was_underscore && !out.is_empty() {
            out.push('_');
            last_was_underscore = true;
        }
    }

    while out.ends_with('_') {
        out.pop();
    }

    if out.is_empty() {
        return fallback.to_string();
    }
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert_str(0, "col_");
    }
    out
}

fn sanitize_column_names(raw_headers: &[String]) -> Vec<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut result = Vec::with_capacity(raw_headers.len());

    for (idx, raw) in raw_headers.iter().enumerate() {
        let base = sanitize_identifier(raw, &format!("col_{}", idx + 1));
        let mut candidate = base.clone();
        let mut suffix = 2usize;
        while seen.contains(&candidate.to_ascii_lowercase()) {
            candidate = format!("{base}_{suffix}");
            suffix += 1;
        }
        seen.insert(candidate.to_ascii_lowercase());
        result.push(candidate);
    }

    result
}

fn looks_like_integer_literal(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    let unsigned = trimmed.strip_prefix(['+', '-']).unwrap_or(trimmed);
    // Preserve leading-zero strings like ZIP codes or IDs ("00123") as TEXT.
    if unsigned.len() > 1 && unsigned.starts_with('0') {
        return false;
    }
    trimmed.parse::<i64>().is_ok()
}

fn looks_like_real_literal(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    let unsigned = trimmed.strip_prefix(['+', '-']).unwrap_or(trimmed);
    if unsigned.len() > 1 && unsigned.starts_with('0') && !unsigned.starts_with("0.") {
        return false;
    }
    trimmed.parse::<f64>().is_ok_and(f64::is_finite)
}

pub fn infer_column_types(parsed: &ParsedCsv, empty_as_null: bool) -> Vec<InferredColumnType> {
    let col_count = parsed.headers.len();
    let mut types = Vec::with_capacity(col_count);

    for col_idx in 0..col_count {
        let mut saw_value = false;
        let mut all_int = true;
        let mut all_real = true;

        for row in &parsed.rows {
            let val = row.get(col_idx).map(String::as_str).unwrap_or("");
            if empty_as_null && val.is_empty() {
                continue;
            }
            saw_value = true;
            if !looks_like_integer_literal(val) {
                all_int = false;
            }
            if !looks_like_real_literal(val) {
                all_real = false;
            }
            if !all_int && !all_real {
                break;
            }
        }

        let inferred = if !saw_value {
            InferredColumnType::Text
        } else if all_int {
            InferredColumnType::Integer
        } else if all_real {
            InferredColumnType::Real
        } else {
            InferredColumnType::Text
        };
        types.push(inferred);
    }

    types
}

pub fn map_csv_to_existing_table(
    parsed: &ParsedCsv,
    table: &TableSchema,
) -> Result<Vec<CsvColumnMapping>, String> {
    if parsed.headers.len() > table.columns.len() {
        return Err(format!(
            "CSV has {} columns, but table \"{}\" only has {} columns.",
            parsed.headers.len(),
            table.name,
            table.columns.len()
        ));
    }

    if parsed.has_header {
        let mut by_name = Vec::with_capacity(parsed.headers.len());
        let mut used = HashSet::new();
        let mut all_matched = true;

        for (csv_idx, header) in parsed.headers.iter().enumerate() {
            let found = table
                .columns
                .iter()
                .find(|col| col.name.eq_ignore_ascii_case(header));
            if let Some(col) = found {
                if !used.insert(col.name.to_ascii_lowercase()) {
                    all_matched = false;
                    break;
                }
                by_name.push(CsvColumnMapping {
                    csv_index: csv_idx,
                    target_name: col.name.clone(),
                    sql_type: col.data_type.clone(),
                });
            } else {
                all_matched = false;
                break;
            }
        }

        if all_matched {
            return Ok(by_name);
        }
    }

    Ok(parsed
        .headers
        .iter()
        .enumerate()
        .map(|(csv_idx, _)| {
            let col = &table.columns[csv_idx];
            CsvColumnMapping {
                csv_index: csv_idx,
                target_name: col.name.clone(),
                sql_type: col.data_type.clone(),
            }
        })
        .collect())
}

pub fn convert_csv_cell(
    raw: &str,
    sql_type: &str,
    empty_as_null: bool,
    column_name: &str,
) -> Result<CellValue, String> {
    if empty_as_null && raw.is_empty() {
        return Ok(CellValue::Null);
    }

    let upper = sql_type.to_ascii_uppercase();
    if upper.contains("INT") {
        return raw
            .trim()
            .parse::<i64>()
            .map(CellValue::Integer)
            .map_err(|_| format!("Invalid integer value for column \"{column_name}\": '{raw}'"));
    }
    if upper.contains("REAL") || upper.contains("FLOA") || upper.contains("DOUB") {
        return raw
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .map(CellValue::Float)
            .ok_or_else(|| {
                format!("Invalid floating-point value for column \"{column_name}\": '{raw}'")
            });
    }
    if upper.contains("NUM") || upper.contains("DEC") {
        let trimmed = raw.trim();
        if let Ok(int_val) = trimmed.parse::<i64>() {
            return Ok(CellValue::Integer(int_val));
        }
        if let Some(float_val) = trimmed.parse::<f64>().ok().filter(|v| v.is_finite()) {
            return Ok(CellValue::Float(float_val));
        }
    }

    Ok(CellValue::Text(raw.to_string()))
}

pub fn build_typed_rows(
    parsed: &ParsedCsv,
    mappings: &[CsvColumnMapping],
    empty_as_null: bool,
) -> Result<Vec<Vec<CellValue>>, String> {
    let mut typed_rows = Vec::with_capacity(parsed.rows.len());

    for (row_idx, raw_row) in parsed.rows.iter().enumerate() {
        let mut values = Vec::with_capacity(mappings.len());
        for map in mappings {
            let raw = raw_row.get(map.csv_index).map(String::as_str).unwrap_or("");
            let cell = convert_csv_cell(raw, &map.sql_type, empty_as_null, &map.target_name)
                .map_err(|err| format!("Row {}: {err}", row_idx + 1))?;
            values.push(cell);
        }
        typed_rows.push(values);
    }

    Ok(typed_rows)
}

pub fn mappings_for_new_table(
    parsed: &ParsedCsv,
    inferred_types: &[InferredColumnType],
) -> Vec<CsvColumnMapping> {
    parsed
        .headers
        .iter()
        .enumerate()
        .map(|(idx, header)| CsvColumnMapping {
            csv_index: idx,
            target_name: header.clone(),
            sql_type: inferred_types
                .get(idx)
                .copied()
                .unwrap_or(InferredColumnType::Text)
                .sql_type()
                .to_string(),
        })
        .collect()
}

pub fn column_metadata_list(mappings: &[CsvColumnMapping]) -> Vec<(String, String)> {
    mappings
        .iter()
        .map(|m| (m.target_name.clone(), m.sql_type.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::metadata::ColumnMetadata;

    #[test]
    fn parses_rfc4180_csv_with_quotes_bom_and_embedded_newlines() {
        let csv = "\u{FEFF}id,\"full name\",notes\r\n1,\"Ada, Lovelace\",\"Line 1\nLine \"\"2\"\"\"\r\n2,Bob,\r\n";
        let parsed = parse_csv_str(csv, true, ',').expect("parse csv");
        assert_eq!(parsed.headers, vec!["id", "full_name", "notes"]);
        assert_eq!(parsed.rows.len(), 2);
        assert_eq!(
            parsed.rows[0],
            vec!["1", "Ada, Lovelace", "Line 1\nLine \"2\""]
        );
        assert_eq!(parsed.rows[1], vec!["2", "Bob", ""]);
    }

    #[test]
    fn infers_column_types_and_preserves_leading_zero_strings() {
        let csv = "id,price,zip\n1,12.50,02138\n2,8,00501\n3,,\n";
        let parsed = parse_csv_str(csv, true, ',').expect("parse csv");
        let inferred = infer_column_types(&parsed, true);
        assert_eq!(
            inferred,
            vec![
                InferredColumnType::Integer,
                InferredColumnType::Real,
                InferredColumnType::Text
            ]
        );
    }

    #[test]
    fn detects_semicolon_and_tab_delimiters() {
        assert_eq!(detect_delimiter("a;b;c\n1;2;3\n", None), ';');
        assert_eq!(
            detect_delimiter("a,b\n1,2\n", Some(Path::new("data.tsv"))),
            '\t'
        );
    }

    #[test]
    fn maps_headers_by_name_onto_existing_table_regardless_of_order() {
        let table = TableSchema {
            name: "users".to_string(),
            columns: vec![
                ColumnMetadata {
                    name: "id".to_string(),
                    data_type: "INTEGER".to_string(),
                    not_null: true,
                    default_value: None,
                    primary_key_position: 1,
                },
                ColumnMetadata {
                    name: "name".to_string(),
                    data_type: "TEXT".to_string(),
                    not_null: true,
                    default_value: None,
                    primary_key_position: 0,
                },
            ],
            foreign_keys: Vec::new(),
        };

        let parsed = parse_csv_str("name,id\nAlice,42\n", true, ',').expect("parse");
        let mappings = map_csv_to_existing_table(&parsed, &table).expect("map");
        assert_eq!(mappings[0].target_name, "name");
        assert_eq!(mappings[1].target_name, "id");

        let rows = build_typed_rows(&parsed, &mappings, true).expect("typed rows");
        assert_eq!(
            rows,
            vec![vec![
                CellValue::Text("Alice".into()),
                CellValue::Integer(42)
            ]]
        );
    }
}

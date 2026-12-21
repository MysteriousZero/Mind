mod mapping;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;

pub use mapping::{
    build_typed_rows, column_metadata_list, infer_column_types, map_csv_to_existing_table,
    mappings_for_new_table,
};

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

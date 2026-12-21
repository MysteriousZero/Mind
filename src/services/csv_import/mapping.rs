use super::{CsvColumnMapping, InferredColumnType, ParsedCsv};
use crate::db::query::CellValue;
use crate::db::schema::TableSchema;
use std::collections::HashSet;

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

use crate::db::metadata::ColumnMetadata;
use crate::db::query::CellValue;
use std::rc::Rc;

pub fn is_numeric_column_type(column: Option<&ColumnMetadata>) -> bool {
    let Some(col) = column else {
        return false;
    };
    let upper = col.data_type.to_ascii_uppercase();
    upper.contains("INT")
        || upper.contains("REAL")
        || upper.contains("FLOA")
        || upper.contains("DOUB")
        || upper.contains("NUM")
        || upper.contains("DEC")
}

pub fn parse_edited_cell_value(
    input: &str,
    original: &CellValue,
    column: Option<&ColumnMetadata>,
) -> Result<CellValue, String> {
    if matches!(original, CellValue::Bytes(_)) {
        return Err("BLOB values cannot be edited inline.".to_string());
    }

    if matches!(original, CellValue::Null) && input.is_empty() {
        return Ok(CellValue::Null);
    }

    let col_name = column.map(|c| c.name.as_str()).unwrap_or("column");
    let declared = column
        .map(|c| c.data_type.to_ascii_uppercase())
        .unwrap_or_default();

    if declared.contains("INT") {
        let trimmed = input.trim();
        return trimmed
            .parse::<i64>()
            .map(CellValue::Integer)
            .map_err(|_| format!("Invalid integer value for column '{col_name}': '{input}'"));
    }

    if declared.contains("REAL") || declared.contains("FLOA") || declared.contains("DOUB") {
        let trimmed = input.trim();
        return trimmed
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .map(CellValue::Float)
            .ok_or_else(|| format!("Invalid numeric value for column '{col_name}': '{input}'"));
    }

    if declared.contains("TEXT") || declared.contains("CHAR") || declared.contains("CLOB") {
        return Ok(CellValue::Text(input.to_string()));
    }

    if declared.contains("NUM") || declared.contains("DEC") {
        let trimmed = input.trim();
        if let Ok(n) = trimmed.parse::<i64>() {
            return Ok(CellValue::Integer(n));
        }
        if let Some(f) = trimmed.parse::<f64>().ok().filter(|v| v.is_finite()) {
            return Ok(CellValue::Float(f));
        }
        return Ok(CellValue::Text(input.to_string()));
    }

    match original {
        CellValue::Integer(_) => {
            if let Ok(n) = input.trim().parse::<i64>() {
                Ok(CellValue::Integer(n))
            } else {
                Ok(CellValue::Text(input.to_string()))
            }
        }
        CellValue::Float(_) => {
            if let Some(f) = input.trim().parse::<f64>().ok().filter(|v| v.is_finite()) {
                Ok(CellValue::Float(f))
            } else {
                Ok(CellValue::Text(input.to_string()))
            }
        }
        _ => Ok(CellValue::Text(input.to_string())),
    }
}

pub type EditErrorCallback = Rc<dyn Fn(&str)>;

pub fn notify_edit_error(callback: &Option<EditErrorCallback>, message: &str) {
    if let Some(cb) = callback.as_ref() {
        cb(message);
    }
}

#[cfg(test)]
mod tests {
    use super::parse_edited_cell_value;
    use crate::db::metadata::ColumnMetadata;
    use crate::db::query::CellValue;

    fn col(name: &str, data_type: &str) -> ColumnMetadata {
        ColumnMetadata {
            name: name.to_string(),
            data_type: data_type.to_string(),
            not_null: false,
            default_value: None,
            primary_key_position: 0,
        }
    }

    #[test]
    fn parses_edited_cell_values_by_column_type() {
        let int_col = col("age", "INTEGER");
        assert_eq!(
            parse_edited_cell_value(" 42 ", &CellValue::Integer(10), Some(&int_col)),
            Ok(CellValue::Integer(42))
        );
        assert!(parse_edited_cell_value("abc", &CellValue::Integer(10), Some(&int_col)).is_err());

        let real_col = col("score", "REAL");
        assert_eq!(
            parse_edited_cell_value("3.25", &CellValue::Float(1.0), Some(&real_col)),
            Ok(CellValue::Float(3.25))
        );
        assert!(parse_edited_cell_value("NaN", &CellValue::Float(1.0), Some(&real_col)).is_err());

        let text_col = col("zip", "TEXT");
        assert_eq!(
            parse_edited_cell_value("007", &CellValue::Text("001".to_string()), Some(&text_col)),
            Ok(CellValue::Text("007".to_string()))
        );

        assert_eq!(
            parse_edited_cell_value("", &CellValue::Null, Some(&int_col)),
            Ok(CellValue::Null)
        );
        assert_eq!(
            parse_edited_cell_value("", &CellValue::Text("x".to_string()), Some(&text_col)),
            Ok(CellValue::Text(String::new()))
        );
    }
}

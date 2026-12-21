use crate::db::error::{DbError, DbResult};
use crate::db::query::{CellValue, QueryResult};
use mongodb::bson::{
    Binary, Bson, DateTime, Decimal128, Document, Regex, oid::ObjectId, spec::BinarySubtype,
};
use std::collections::BTreeSet;
use std::str::FromStr;

pub(super) fn bson_to_cell(v: &Bson) -> CellValue {
    match v {
        Bson::Null | Bson::Undefined => CellValue::Null,
        Bson::Int32(n) => CellValue::Integer(i64::from(*n)),
        Bson::Int64(n) => CellValue::Integer(*n),
        Bson::Double(f) => CellValue::Float(*f),
        Bson::Decimal128(d) => CellValue::Text(d.to_string()),
        Bson::Boolean(b) => CellValue::Text(b.to_string()),
        Bson::String(s) => CellValue::Text(s.clone()),
        Bson::ObjectId(oid) => CellValue::Text(oid.to_hex()),
        Bson::DateTime(dt) => CellValue::Text(
            dt.try_to_rfc3339_string()
                .unwrap_or_else(|_| dt.to_string()),
        ),
        Bson::Timestamp(ts) => CellValue::Text(format!(
            "{{\"$timestamp\":{{\"t\":{},\"i\":{}}}}}",
            ts.time, ts.increment
        )),
        Bson::RegularExpression(re) => CellValue::Text(format!("/{}/{}", re.pattern, re.options)),
        Bson::MinKey => CellValue::Text("{\"$minKey\":1}".into()),
        Bson::MaxKey => CellValue::Text("{\"$maxKey\":1}".into()),
        Bson::Binary(bin) => CellValue::Bytes(bin.bytes.clone()),
        Bson::Document(_) | Bson::Array(_) => {
            let json = v.clone().into_canonical_extjson();
            CellValue::Text(json.to_string())
        }
        other => CellValue::Text(other.to_string()),
    }
}

pub(super) fn cell_to_bson(v: &CellValue, parse_oid: bool) -> DbResult<Bson> {
    match v {
        CellValue::Null => Ok(Bson::Null),
        CellValue::Integer(n) => Ok(Bson::Int64(*n)),
        CellValue::Float(f) => Ok(Bson::Double(*f)),
        CellValue::Bytes(b) => Ok(Bson::Binary(Binary {
            subtype: BinarySubtype::Generic,
            bytes: b.clone(),
        })),
        CellValue::Text(s) => {
            let trimmed = s.trim();
            if parse_oid
                && trimmed.len() == 24
                && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
                && let Ok(oid) = ObjectId::parse_str(trimmed)
            {
                return Ok(Bson::ObjectId(oid));
            }
            if (trimmed.starts_with('{') && trimmed.ends_with('}'))
                || (trimmed.starts_with('[') && trimmed.ends_with(']'))
            {
                return parse_extended_json_bson(trimmed);
            }
            Ok(Bson::String(s.clone()))
        }
    }
}

/// Converts an edited `CellValue` back to BSON while preserving the existing field's BSON type.
pub(super) fn cell_to_typed_bson(v: &CellValue, existing: Option<&Bson>) -> DbResult<Bson> {
    if matches!(v, CellValue::Null) {
        return Ok(Bson::Null);
    }
    let Some(orig) = existing else {
        return cell_to_bson(v, false);
    };

    let text = v.display_text();
    let trimmed = text.trim();

    match orig {
        Bson::Null | Bson::Undefined => cell_to_bson(v, false),
        Bson::ObjectId(_) => ObjectId::parse_str(trimmed)
            .map(Bson::ObjectId)
            .map_err(|_| DbError::InvalidOperation(format!("Invalid ObjectId '{trimmed}': expected 24 hex characters."))),
        Bson::Int32(_) => {
            let n = trimmed.parse::<i32>().map_err(|_| {
                DbError::InvalidOperation(format!("Invalid Int32 value: '{trimmed}'."))
            })?;
            Ok(Bson::Int32(n))
        }
        Bson::Int64(_) => {
            let n = trimmed.parse::<i64>().map_err(|_| {
                DbError::InvalidOperation(format!("Invalid Int64 value: '{trimmed}'."))
            })?;
            Ok(Bson::Int64(n))
        }
        Bson::Double(_) => {
            let f = trimmed
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite())
                .ok_or_else(|| {
                    DbError::InvalidOperation(format!("Invalid Double value: '{trimmed}'."))
                })?;
            Ok(Bson::Double(f))
        }
        Bson::Decimal128(_) => Decimal128::from_str(trimmed)
            .map(Bson::Decimal128)
            .map_err(|_| {
                DbError::InvalidOperation(format!("Invalid Decimal128 value: '{trimmed}'."))
            }),
        Bson::Boolean(_) => match trimmed.to_ascii_lowercase().as_str() {
            "true" => Ok(Bson::Boolean(true)),
            "false" => Ok(Bson::Boolean(false)),
            _ => Err(DbError::InvalidOperation(format!(
                "Invalid Boolean value '{trimmed}': expected 'true' or 'false'."
            ))),
        },
        Bson::DateTime(_) => DateTime::parse_rfc3339_str(trimmed)
            .map(Bson::DateTime)
            .map_err(|e| {
                DbError::InvalidOperation(format!(
                    "Invalid DateTime '{trimmed}' (expected RFC 3339, e.g. 2026-12-21T00:00:00Z): {e}"
                ))
            }),
        Bson::RegularExpression(_) => parse_regex_literal(trimmed),
        Bson::Document(_) => {
            let bson = parse_extended_json_bson(trimmed)?;
            if !matches!(bson, Bson::Document(_)) {
                return Err(DbError::InvalidOperation(
                    "Expected a JSON object `{ ... }` for Document field.".into(),
                ));
            }
            Ok(bson)
        }
        Bson::Array(_) => {
            let bson = parse_extended_json_bson(trimmed)?;
            if !matches!(bson, Bson::Array(_)) {
                return Err(DbError::InvalidOperation(
                    "Expected a JSON array `[ ... ]` for Array field.".into(),
                ));
            }
            Ok(bson)
        }
        Bson::String(_) => match v {
            CellValue::Text(s) => Ok(Bson::String(s.clone())),
            _ => Ok(Bson::String(text)),
        },
        Bson::Binary(_) | Bson::Timestamp(_) | Bson::MinKey | Bson::MaxKey => {
            Err(DbError::InvalidOperation(format!(
                "BSON type '{}' cannot be edited inline.",
                infer_bson_type(orig)
            )))
        }
        other => Err(DbError::InvalidOperation(format!(
            "BSON type '{}' cannot be edited inline.",
            infer_bson_type(other)
        ))),
    }
}

fn parse_regex_literal(trimmed: &str) -> DbResult<Bson> {
    if let Some(rest) = trimmed.strip_prefix('/')
        && let Some(end) = rest.rfind('/')
    {
        return Ok(Bson::RegularExpression(Regex {
            pattern: rest[..end].to_string(),
            options: rest[end + 1..].to_string(),
        }));
    }
    Err(DbError::InvalidOperation(
        "Invalid RegularExpression: expected `/pattern/options`.".into(),
    ))
}

pub(super) fn parse_extended_json_bson(raw: &str) -> DbResult<Bson> {
    let val: serde_json::Value = serde_json::from_str(raw)
        .map_err(|e| DbError::InvalidOperation(format!("Invalid JSON value '{raw}': {e}")))?;
    Bson::try_from(val)
        .map_err(|e| DbError::InvalidOperation(format!("Could not convert JSON to BSON: {e}")))
}

pub(super) fn infer_bson_type(v: &Bson) -> &'static str {
    match v {
        Bson::Null | Bson::Undefined => "Null",
        Bson::Int32(_) => "Int32",
        Bson::Int64(_) => "Int64",
        Bson::Double(_) => "Double",
        Bson::Decimal128(_) => "Decimal128",
        Bson::Boolean(_) => "Bool",
        Bson::String(_) => "String",
        Bson::ObjectId(_) => "ObjectId",
        Bson::DateTime(_) => "DateTime",
        Bson::Timestamp(_) => "Timestamp",
        Bson::RegularExpression(_) => "Regex",
        Bson::MinKey => "MinKey",
        Bson::MaxKey => "MaxKey",
        Bson::Binary(_) => "Binary",
        Bson::Array(_) => "Array",
        Bson::Document(_) => "Document",
        _ => "Bson",
    }
}

pub(super) fn collect_column_names(docs: &[Document]) -> Vec<String> {
    let mut has_id = false;
    let mut others = BTreeSet::new();
    for doc in docs {
        for key in doc.keys() {
            if key == "_id" {
                has_id = true;
            } else {
                others.insert(key.clone());
            }
        }
    }
    let mut columns = Vec::with_capacity(others.len() + usize::from(has_id));
    if has_id {
        columns.push("_id".to_string());
    }
    columns.extend(others);
    columns
}

pub(super) fn docs_to_query_result(docs: &[Document], affected_rows: Option<usize>) -> QueryResult {
    if docs.is_empty() {
        return QueryResult {
            columns: Vec::new(),
            rows: Vec::new(),
            affected_rows,
        };
    }
    let columns = collect_column_names(docs);
    let rows = docs
        .iter()
        .map(|doc| {
            columns
                .iter()
                .map(|col| doc.get(col).map(bson_to_cell).unwrap_or(CellValue::Null))
                .collect()
        })
        .collect();
    QueryResult {
        columns,
        rows,
        affected_rows: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mongodb::bson::{Timestamp, doc};

    #[test]
    fn preserves_all_bson_types_and_validates_typed_edits() {
        let oid = ObjectId::new();
        let dec = Decimal128::from_str("19.99").unwrap();
        let dt = DateTime::parse_rfc3339_str("2026-12-21T08:00:00Z").unwrap();
        let ts = Timestamp {
            time: 100,
            increment: 1,
        };
        let re = Regex {
            pattern: "^foo".into(),
            options: "i".into(),
        };

        let docs = vec![doc! {
            "_id": oid,
            "dec": dec,
            "dt": dt,
            "ts": ts,
            "re": re,
            "min": Bson::MinKey,
            "max": Bson::MaxKey,
            "i32": 7_i32,
        }];
        let res = docs_to_query_result(&docs, None);
        assert!(res.columns.contains(&"dec".to_string()));

        // Type-preserving edits
        assert_eq!(
            cell_to_typed_bson(&CellValue::Text("42".into()), Some(&Bson::Int32(1))).unwrap(),
            Bson::Int32(42)
        );
        assert_eq!(
            cell_to_typed_bson(
                &CellValue::Text("123.45".into()),
                Some(&Bson::Decimal128(dec))
            )
            .unwrap(),
            Bson::Decimal128(Decimal128::from_str("123.45").unwrap())
        );
        assert_eq!(
            cell_to_typed_bson(
                &CellValue::Text(oid.to_hex()),
                Some(&Bson::ObjectId(ObjectId::new()))
            )
            .unwrap(),
            Bson::ObjectId(oid)
        );
        assert!(
            cell_to_typed_bson(
                &CellValue::Text("not-an-oid".into()),
                Some(&Bson::ObjectId(oid))
            )
            .is_err()
        );
        assert!(cell_to_typed_bson(&CellValue::Text("x".into()), Some(&Bson::MinKey)).is_err());
    }
}

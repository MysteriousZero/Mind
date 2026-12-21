use crate::db::error::{DbError, DbResult};
use crate::db::query::{CellValue, QueryResult};
use mongodb::bson::{Binary, Bson, Document, oid::ObjectId, spec::BinarySubtype};
use std::collections::BTreeSet;

pub(super) fn bson_to_cell(v: &Bson) -> CellValue {
    match v {
        Bson::Null | Bson::Undefined => CellValue::Null,
        Bson::Int32(n) => CellValue::Integer(i64::from(*n)),
        Bson::Int64(n) => CellValue::Integer(*n),
        Bson::Double(f) => CellValue::Float(*f),
        Bson::Boolean(b) => CellValue::Text(b.to_string()),
        Bson::String(s) => CellValue::Text(s.clone()),
        Bson::ObjectId(oid) => CellValue::Text(oid.to_hex()),
        Bson::DateTime(dt) => CellValue::Text(
            dt.try_to_rfc3339_string()
                .unwrap_or_else(|_| dt.to_string()),
        ),
        Bson::Binary(bin) => CellValue::Bytes(bin.bytes.clone()),
        Bson::Document(_) | Bson::Array(_) => {
            let json: serde_json::Value = v.clone().into();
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
                let json: serde_json::Value = serde_json::from_str(trimmed).map_err(|e| {
                    DbError::InvalidOperation(format!("Invalid JSON value '{trimmed}': {e}"))
                })?;
                return Bson::try_from(json).map_err(|e| {
                    DbError::InvalidOperation(format!("Could not convert JSON to BSON: {e}"))
                });
            }
            Ok(Bson::String(s.clone()))
        }
    }
}

pub(super) fn infer_bson_type(v: &Bson) -> &'static str {
    match v {
        Bson::Null | Bson::Undefined => "Null",
        Bson::Int32(_) => "Int32",
        Bson::Int64(_) => "Int64",
        Bson::Double(_) => "Double",
        Bson::Boolean(_) => "Bool",
        Bson::String(_) => "String",
        Bson::ObjectId(_) => "ObjectId",
        Bson::DateTime(_) => "DateTime",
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

pub(super) fn parse_json_doc(raw: &str) -> DbResult<Document> {
    let val: serde_json::Value =
        serde_json::from_str(raw.trim()).map_err(|e| DbError::SqlInput {
            message: format!("Invalid MongoDB JSON document: {e}"),
            offset: None,
        })?;
    let bson = Bson::try_from(val).map_err(|e| DbError::SqlInput {
        message: format!("Could not convert JSON to BSON: {e}"),
        offset: None,
    })?;
    bson.as_document()
        .cloned()
        .ok_or_else(|| DbError::SqlInput {
            message: "Expected a JSON object `{ ... }`.".into(),
            offset: None,
        })
}

pub(super) fn parse_json_array(raw: &str) -> DbResult<Vec<Document>> {
    let val: serde_json::Value =
        serde_json::from_str(raw.trim()).map_err(|e| DbError::SqlInput {
            message: format!("Invalid MongoDB JSON array: {e}"),
            offset: None,
        })?;
    let arr = val.as_array().ok_or_else(|| DbError::SqlInput {
        message: "Expected a JSON array `[ ... ]`.".into(),
        offset: None,
    })?;
    arr.iter()
        .map(|item| {
            let bson = Bson::try_from(item.clone()).map_err(|e| DbError::SqlInput {
                message: format!("Could not convert JSON array item to BSON: {e}"),
                offset: None,
            })?;
            bson.as_document()
                .cloned()
                .ok_or_else(|| DbError::SqlInput {
                    message: "Expected JSON objects inside array.".into(),
                    offset: None,
                })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mongodb::bson::doc;

    #[test]
    fn converts_bson_values_and_flattens_documents() {
        let oid = ObjectId::new();
        let docs = vec![
            doc! { "_id": oid, "name": "Alice", "age": 30_i64 },
            doc! { "_id": "custom", "name": "Bob", "active": true },
        ];
        let res = docs_to_query_result(&docs, None);
        assert_eq!(res.columns, vec!["_id", "active", "age", "name"]);
        assert_eq!(res.rows[0][0], CellValue::Text(oid.to_hex()));
        assert_eq!(res.rows[0][1], CellValue::Null);
        assert_eq!(res.rows[0][2], CellValue::Integer(30));
        assert_eq!(res.rows[1][1], CellValue::Text("true".into()));
    }
}

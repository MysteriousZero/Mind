use super::super::bson_conv::{
    bson_to_cell, cell_to_bson, docs_to_query_result, infer_bson_type, parse_extended_json_bson,
};
use super::super::uri::collect_cursor;
use crate::db::error::{DbError, DbResult};
use crate::db::metadata::ColumnMetadata;
use crate::db::query::{CellValue, RowLocator};
use mongodb::bson::{Bson, Document, doc};
use std::collections::BTreeMap;

pub(in crate::db::mongodb) fn validate_inline_field_name(column_name: &str) -> DbResult<()> {
    if column_name.contains('.') || column_name.starts_with('$') {
        return Err(DbError::InvalidOperation(format!(
            "Inline editing of field '{column_name}' containing '.' or starting with '$' is not supported."
        )));
    }
    Ok(())
}

pub(in crate::db::mongodb) fn build_id_locator(id: &Bson) -> RowLocator {
    let ext = id.clone().into_canonical_extjson().to_string();
    RowLocator::PrimaryKey(vec![
        ("_id".into(), bson_to_cell(id)),
        ("_id_extjson".into(), CellValue::Text(ext)),
    ])
}

pub(in crate::db::mongodb) fn extract_id_bson(locator: &RowLocator) -> DbResult<Bson> {
    let RowLocator::PrimaryKey(pairs) = locator else {
        return Err(DbError::InvalidOperation(
            "MongoDB document mutations require `_id` locator.".into(),
        ));
    };
    if let Some((_, CellValue::Text(ext))) = pairs.iter().find(|(k, _)| k == "_id_extjson") {
        return parse_extended_json_bson(ext);
    }
    let (_, val) = pairs
        .iter()
        .find(|(k, _)| k == "_id")
        .ok_or_else(|| DbError::InvalidOperation("Missing `_id` in row locator.".into()))?;
    cell_to_bson(val)
}

pub(super) async fn sample_field_names(coll: &mongodb::Collection<Document>) -> Vec<String> {
    let Ok(cursor) = coll.find(doc! {}).limit(10).await else {
        return Vec::new();
    };
    let Ok(docs) = collect_cursor(cursor).await else {
        return Vec::new();
    };
    docs_to_query_result(&docs, None)
        .columns
        .into_iter()
        .filter(|c| c != "_id")
        .collect()
}

pub(super) fn build_page_columns(docs: &[Document], col_names: &[String]) -> Vec<ColumnMetadata> {
    let mut inferred: BTreeMap<&str, &'static str> = BTreeMap::new();
    for doc in docs {
        for (k, v) in doc {
            inferred
                .entry(k.as_str())
                .or_insert_with(|| infer_bson_type(v));
        }
    }
    col_names
        .iter()
        .map(|name| ColumnMetadata {
            name: name.clone(),
            data_type: inferred
                .get(name.as_str())
                .copied()
                .unwrap_or("Bson")
                .into(),
            not_null: name == "_id",
            default_value: None,
            primary_key_position: i32::from(name == "_id"),
        })
        .collect()
}

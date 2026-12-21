mod helpers;

pub(in crate::db::mongodb) use helpers::{
    build_id_locator, extract_id_bson, validate_inline_field_name,
};

use self::helpers::{build_page_columns, sample_field_names};
use super::bson_conv::{cell_to_bson, cell_to_typed_bson, docs_to_query_result};
use super::connection::MongoDatabase;
use super::uri::{collect_cursor, collect_session_cursor, map_mongo_err};
use crate::db::error::{DbError, DbResult};
use crate::db::metadata::ColumnMetadata;
use crate::db::query::{CellValue, RowLocator, SortDirection, TablePage, TableQuery};
use mongodb::bson::{Bson, Document, doc};

impl MongoDatabase {
    pub fn fetch_table_rows(&self, query: &TableQuery) -> DbResult<TablePage> {
        let mut checkout = self.checkout_session()?;
        self.runtime.block_on(async {
            let mut sess = checkout.session.as_mut();
            let coll = self.db().collection::<Document>(&query.table_name);
            let mut filter = match query
                .filter_where
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(raw) => {
                    let val: serde_json::Value =
                        serde_json::from_str(raw).map_err(|e| DbError::SqlInput {
                            message: format!("Invalid MongoDB filter JSON: {e}"),
                            offset: None,
                        })?;
                    let bson = Bson::try_from(val).map_err(|e| DbError::SqlInput {
                        message: format!("Invalid MongoDB filter BSON: {e}"),
                        offset: None,
                    })?;
                    bson.as_document()
                        .cloned()
                        .ok_or_else(|| DbError::SqlInput {
                            message: "Filter must be a JSON object `{ ... }`.".into(),
                            offset: None,
                        })?
                }
                None => Document::new(),
            };

            if let Some(search) = query
                .search_text
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let sample_cols = sample_field_names(&coll).await;
                if !sample_cols.is_empty() {
                    let escaped = escape_regex_literal(search);
                    let regex = doc! { "$regex": escaped, "$options": "i" };
                    let or_clauses: Vec<Document> = sample_cols
                        .into_iter()
                        .map(|c| doc! { c: regex.clone() })
                        .collect();
                    if filter.is_empty() {
                        filter.insert("$or", or_clauses);
                    } else {
                        filter = doc! { "$and": [ filter, { "$or": or_clauses } ] };
                    }
                }
            }

            let total_rows = if let Some(s) = sess.as_deref_mut() {
                coll.count_documents(filter.clone()).session(s).await
            } else {
                coll.count_documents(filter.clone()).await
            }
            .map_err(|e| map_mongo_err("countDocuments", e))? as usize;

            let mut find = coll
                .find(filter)
                .skip(query.offset as u64)
                .limit(query.limit as i64);
            if let Some(sort_col) = query.sort_column.as_deref().filter(|s| !s.is_empty()) {
                let dir = if query.sort_direction == Some(SortDirection::Desc) {
                    -1
                } else {
                    1
                };
                find = find.sort(doc! { sort_col: dir });
            }

            let docs = if let Some(s) = sess {
                let cursor = find
                    .session(&mut *s)
                    .await
                    .map_err(|e| map_mongo_err("find", e))?;
                collect_session_cursor(cursor, s).await?
            } else {
                let cursor = find.await.map_err(|e| map_mongo_err("find", e))?;
                collect_cursor(cursor).await?
            };
            let result = docs_to_query_result(&docs, None);

            let mut columns = build_page_columns(&docs, &result.columns);
            let editable = docs.is_empty() || result.columns.iter().any(|c| c == "_id");
            if docs.is_empty() && columns.is_empty() {
                columns.push(ColumnMetadata {
                    name: "_id".into(),
                    data_type: "ObjectId".into(),
                    not_null: false,
                    primary_key_position: 1,
                    default_value: None,
                });
            }
            let locators = if editable {
                docs.iter()
                    .map(|d| d.get("_id").map(build_id_locator))
                    .collect()
            } else {
                vec![None; docs.len()]
            };

            Ok(TablePage {
                result,
                total_rows,
                editable,
                columns,
                row_locators: locators,
                read_only_reason: if editable {
                    None
                } else {
                    Some("Documents without `_id` are read-only.".into())
                },
            })
        })
    }

    pub fn update_table_cell(
        &self,
        table_name: &str,
        locator: &RowLocator,
        column_name: &str,
        new_value: &CellValue,
    ) -> DbResult<(Vec<CellValue>, RowLocator)> {
        let id_bson = extract_id_bson(locator)?;
        if column_name == "_id" {
            return Err(DbError::InvalidOperation(
                "MongoDB `_id` is immutable and cannot be edited in-place.".into(),
            ));
        }
        validate_inline_field_name(column_name)?;
        let filter = doc! { "_id": id_bson };

        let mut checkout = self.checkout_session()?;
        self.runtime.block_on(async {
            let mut sess = checkout.session.as_mut();
            let coll = self.db().collection::<Document>(table_name);
            let existing_doc = if let Some(s) = sess.as_deref_mut() {
                coll.find_one(filter.clone()).session(s).await
            } else {
                coll.find_one(filter.clone()).await
            }
            .map_err(|e| map_mongo_err("findOne", e))?
            .ok_or_else(|| DbError::InvalidOperation("Target document no longer exists.".into()))?;

            let bson_val = cell_to_typed_bson(new_value, existing_doc.get(column_name))?;
            let update = doc! { "$set": { column_name: bson_val } };

            let res = if let Some(s) = sess.as_deref_mut() {
                coll.update_one(filter.clone(), update).session(s).await
            } else {
                coll.update_one(filter.clone(), update).await
            }
            .map_err(|e| map_mongo_err("updateOne", e))?;
            if res.matched_count != 1 {
                return Err(DbError::InvalidOperation(format!(
                    "Expected 1 matched document, found {}.",
                    res.matched_count
                )));
            }
            let updated_doc = if let Some(s) = sess {
                coll.find_one(filter).session(&mut *s).await
            } else {
                coll.find_one(filter).await
            }
            .map_err(|e| map_mongo_err("findOne", e))?
            .ok_or_else(|| {
                DbError::InvalidOperation("Updated document no longer exists.".into())
            })?;
            let result = docs_to_query_result(&[updated_doc], None);
            let row_cells = result.rows.into_iter().next().unwrap_or_default();
            Ok((row_cells, locator.clone()))
        })
    }

    pub fn insert_table_row(
        &self,
        table_name: &str,
        values: &[(String, CellValue)],
    ) -> DbResult<()> {
        let mut doc = Document::new();
        for (key, val) in values {
            let bson = cell_to_bson(val)?;
            if key == "_id" && matches!(bson, Bson::Null) {
                continue;
            }
            doc.insert(key.clone(), bson);
        }
        let mut checkout = self.checkout_session()?;
        self.runtime.block_on(async {
            let coll = self.db().collection::<Document>(table_name);
            if let Some(s) = checkout.session.as_mut() {
                coll.insert_one(doc).session(&mut *s).await
            } else {
                coll.insert_one(doc).await
            }
            .map_err(|e| map_mongo_err("insertOne", e))?;
            Ok(())
        })
    }

    pub fn delete_table_row(&self, table_name: &str, locator: &RowLocator) -> DbResult<()> {
        let id_bson = extract_id_bson(locator)?;
        let mut checkout = self.checkout_session()?;
        self.runtime.block_on(async {
            let coll = self.db().collection::<Document>(table_name);
            let res = if let Some(s) = checkout.session.as_mut() {
                coll.delete_one(doc! { "_id": id_bson })
                    .session(&mut *s)
                    .await
            } else {
                coll.delete_one(doc! { "_id": id_bson }).await
            }
            .map_err(|e| map_mongo_err("deleteOne", e))?;
            if res.deleted_count != 1 {
                return Err(DbError::InvalidOperation(format!(
                    "Expected 1 deleted document, found {}.",
                    res.deleted_count
                )));
            }
            Ok(())
        })
    }
}

fn escape_regex_literal(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if matches!(
            ch,
            '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$'
        ) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::escape_regex_literal;

    #[test]
    fn escapes_regex_metacharacters_for_literal_search() {
        assert_eq!(
            escape_regex_literal("foo[0].bar+(baz)*?^$|{1}\\"),
            r"foo\[0\]\.bar\+\(baz\)\*\?\^\$\|\{1\}\\"
        );
        assert_eq!(escape_regex_literal("plain_text-123"), "plain_text-123");
    }

    #[test]
    fn treats_existing_backslashes_as_literal_search_text() {
        assert_eq!(
            escape_regex_literal(r"C:\資料\report\.[1]"),
            r"C:\\資料\\report\\\.\[1\]"
        );
    }

    #[test]
    fn preserves_empty_and_unicode_search_text() {
        assert_eq!(escape_regex_literal(""), "");
        assert_eq!(escape_regex_literal("café 資料 🧪 /-"), "café 資料 🧪 /-");
    }
}

use super::bson_conv::infer_bson_type;
use super::uri::map_mongo_err;
use crate::db::error::DbResult;
use crate::db::metadata::ColumnMetadata;
use crate::db::schema::{SchemaObject, SchemaObjectType, SchemaSnapshot, TableSchema};
use mongodb::bson::{Bson, Document, doc};
use mongodb::results::CollectionType;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const DEFAULT_SCHEMA_SAMPLE_LIMIT: i64 = 50;

impl super::connection::MongoDatabase {
    pub fn load_schema_snapshot(&self) -> DbResult<SchemaSnapshot> {
        self.load_schema_snapshot_with_sample_limit(DEFAULT_SCHEMA_SAMPLE_LIMIT)
    }

    pub fn load_schema_snapshot_with_sample_limit(
        &self,
        sample_limit: i64,
    ) -> DbResult<SchemaSnapshot> {
        let effective_limit = sample_limit.clamp(1, 500);
        self.runtime.block_on(async {
            let all_dbs = self
                .client
                .list_database_names()
                .await
                .unwrap_or_else(|_| vec![self.active_db.clone()]);

            let mut schemas: Vec<String> = all_dbs
                .into_iter()
                .filter(|name| {
                    name == &self.active_db
                        || !matches!(name.as_str(), "admin" | "local" | "config")
                })
                .collect();
            if !schemas.contains(&self.active_db) {
                schemas.insert(0, self.active_db.clone());
            }

            let mut snapshot = SchemaSnapshot {
                schemas,
                ..Default::default()
            };

            let db = self.db();
            let mut cursor = db
                .list_collections()
                .await
                .map_err(|e| map_mongo_err("listCollections", e))?;

            let mut collection_names = Vec::new();
            while cursor
                .advance()
                .await
                .map_err(|e| map_mongo_err("listCollections cursor", e))?
            {
                let spec = cursor
                    .deserialize_current()
                    .map_err(|e| map_mongo_err("collection spec", e))?;
                let name = spec.name;
                if name.starts_with("system.") {
                    continue;
                }
                if spec.collection_type == CollectionType::View {
                    let view_on = spec
                        .options
                        .view_on
                        .as_deref()
                        .map(|v| format!("view on {v}"))
                        .unwrap_or_else(|| "view".to_string());
                    snapshot.objects.push(SchemaObject {
                        name,
                        object_type: SchemaObjectType::View,
                        table_name: None,
                        detail: Some(view_on),
                        sql: None,
                    });
                } else {
                    snapshot.objects.push(SchemaObject {
                        name: name.clone(),
                        object_type: SchemaObjectType::Table,
                        table_name: None,
                        detail: Some("collection".into()),
                        sql: None,
                    });
                    collection_names.push(name);
                }
            }

            collection_names.sort();
            for coll_name in collection_names {
                let coll = db.collection::<Document>(&coll_name);
                let columns = infer_collection_columns(&coll, effective_limit).await;
                snapshot.tables.push(TableSchema {
                    name: coll_name.clone(),
                    columns,
                    foreign_keys: Vec::new(),
                });

                if let Ok(mut idx_cursor) = coll.list_indexes().await {
                    while idx_cursor.advance().await.unwrap_or(false) {
                        if let Ok(idx) = idx_cursor.deserialize_current() {
                            let idx_name = idx
                                .options
                                .as_ref()
                                .and_then(|o| o.name.clone())
                                .unwrap_or_else(|| "index".into());
                            let keys_json: serde_json::Value = Bson::Document(idx.keys).into();
                            let mut flags = Vec::new();
                            if idx.options.as_ref().and_then(|o| o.unique) == Some(true) {
                                flags.push("UNIQUE".to_string());
                            }
                            if idx.options.as_ref().and_then(|o| o.sparse) == Some(true) {
                                flags.push("SPARSE".to_string());
                            }
                            if let Some(ttl) = idx.options.as_ref().and_then(|o| o.expire_after) {
                                flags.push(format!("TTL {}s", ttl.as_secs()));
                            }
                            if flags.is_empty() {
                                flags.push("INDEX".to_string());
                            }
                            snapshot.objects.push(SchemaObject {
                                name: idx_name,
                                object_type: SchemaObjectType::Index,
                                table_name: Some(coll_name.clone()),
                                detail: Some(flags.join(" · ")),
                                sql: Some(keys_json.to_string()),
                            });
                        }
                    }
                }
            }

            Ok(snapshot)
        })
    }
}

async fn infer_collection_columns(
    coll: &mongodb::Collection<Document>,
    sample_limit: i64,
) -> Vec<ColumnMetadata> {
    let Ok(cursor) = coll.find(doc! {}).limit(sample_limit).await else {
        return default_id_column();
    };
    let Ok(docs) = super::uri::collect_cursor(cursor).await else {
        return default_id_column();
    };
    summarize_sampled_documents(&docs)
}

pub(super) fn summarize_sampled_documents(docs: &[Document]) -> Vec<ColumnMetadata> {
    if docs.is_empty() {
        return default_id_column();
    }

    let total_docs = docs.len();
    let mut stats: BTreeMap<String, (usize, BTreeSet<&'static str>)> = BTreeMap::new();

    for doc in docs {
        for (key, val) in doc {
            let entry = stats
                .entry(key.clone())
                .or_insert_with(|| (0, BTreeSet::new()));
            entry.0 += 1;
            entry.1.insert(infer_bson_type(val));
        }
    }

    let mut cols = Vec::with_capacity(stats.len());
    if let Some((count, types)) = stats.remove("_id") {
        cols.push(ColumnMetadata {
            name: "_id".into(),
            data_type: format_inferred_type(&types, count < total_docs, false),
            not_null: count == total_docs && !types.contains("Null"),
            default_value: None,
            primary_key_position: 1,
        });
    }

    for (name, (count, types)) in stats {
        let is_optional = count < total_docs || types.contains("Null");
        cols.push(ColumnMetadata {
            name,
            data_type: format_inferred_type(&types, is_optional, true),
            not_null: false,
            default_value: None,
            primary_key_position: 0,
        });
    }
    cols
}

fn format_inferred_type(
    types: &BTreeSet<&'static str>,
    is_optional: bool,
    mark_inferred: bool,
) -> String {
    let mut list: Vec<&'static str> = types.iter().copied().collect();
    if list.is_empty() {
        list.push("Bson");
    }
    let joined = list.join(" | ");
    let opt = if is_optional { "?" } else { "" };
    if mark_inferred {
        format!("{joined}{opt} (inferred)")
    } else {
        format!("{joined}{opt}")
    }
}

fn default_id_column() -> Vec<ColumnMetadata> {
    vec![ColumnMetadata {
        name: "_id".into(),
        data_type: "ObjectId".into(),
        not_null: true,
        default_value: None,
        primary_key_position: 1,
    }]
}

#[cfg(test)]
mod tests {
    use super::summarize_sampled_documents;
    use mongodb::bson::{Document, doc, oid::ObjectId};

    #[test]
    fn infers_mixed_types_and_optional_fields_across_sampled_documents() {
        assert_eq!(summarize_sampled_documents(&[]).len(), 1);

        let docs: Vec<Document> = vec![
            doc! { "_id": ObjectId::new(), "age": 30_i32, "tags": ["a"], "meta": { "vip": true } },
            doc! { "_id": ObjectId::new(), "age": "thirty", "email": "b@x.com" },
        ];
        let cols = summarize_sampled_documents(&docs);
        assert_eq!(cols[0].name, "_id");
        assert_eq!(cols[0].primary_key_position, 1);

        let age = cols.iter().find(|c| c.name == "age").unwrap();
        assert_eq!(age.data_type, "Int32 | String (inferred)");

        let email = cols.iter().find(|c| c.name == "email").unwrap();
        assert_eq!(email.data_type, "String? (inferred)");
        assert!(!email.not_null);

        let meta = cols.iter().find(|c| c.name == "meta").unwrap();
        assert_eq!(meta.data_type, "Document? (inferred)");
    }
}

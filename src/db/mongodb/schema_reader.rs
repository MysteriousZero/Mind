use super::bson_conv::infer_bson_type;
use super::connection::MongoDatabase;
use super::uri::{collect_cursor, map_mongo_err};
use crate::db::error::DbResult;
use crate::db::metadata::ColumnMetadata;
use crate::db::schema::{SchemaObject, SchemaObjectType, SchemaSnapshot, TableSchema};
use mongodb::bson::{Bson, Document, doc};
use mongodb::results::CollectionType;
use std::collections::BTreeMap;

const SAMPLE_LIMIT: i64 = 20;

impl MongoDatabase {
    pub fn load_schema_snapshot(&self) -> DbResult<SchemaSnapshot> {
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
                    snapshot.objects.push(SchemaObject {
                        name,
                        object_type: SchemaObjectType::View,
                        table_name: None,
                        detail: Some("view".into()),
                        sql: None,
                    });
                } else {
                    snapshot.objects.push(SchemaObject {
                        name: name.clone(),
                        object_type: SchemaObjectType::Table,
                        table_name: None,
                        detail: None,
                        sql: None,
                    });
                    collection_names.push(name);
                }
            }

            collection_names.sort();
            for coll_name in collection_names {
                let coll = db.collection::<Document>(&coll_name);
                let columns = infer_collection_columns(&coll).await;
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
                            let unique =
                                idx.options.as_ref().and_then(|o| o.unique).unwrap_or(false);
                            snapshot.objects.push(SchemaObject {
                                name: idx_name,
                                object_type: SchemaObjectType::Index,
                                table_name: Some(coll_name.clone()),
                                detail: Some(if unique { "UNIQUE" } else { "INDEX" }.into()),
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

async fn infer_collection_columns(coll: &mongodb::Collection<Document>) -> Vec<ColumnMetadata> {
    let Ok(cursor) = coll.find(doc! {}).limit(SAMPLE_LIMIT).await else {
        return default_id_column();
    };
    let Ok(docs) = collect_cursor(cursor).await else {
        return default_id_column();
    };
    if docs.is_empty() {
        return default_id_column();
    }

    let mut types: BTreeMap<String, &'static str> = BTreeMap::new();
    for doc in &docs {
        for (k, v) in doc {
            types.entry(k.clone()).or_insert_with(|| infer_bson_type(v));
        }
    }

    let mut cols = Vec::with_capacity(types.len());
    if let Some(id_ty) = types.remove("_id") {
        cols.push(ColumnMetadata {
            name: "_id".into(),
            data_type: id_ty.into(),
            not_null: true,
            default_value: None,
            primary_key_position: 1,
        });
    }
    for (name, ty) in types {
        cols.push(ColumnMetadata {
            name,
            data_type: ty.into(),
            not_null: false,
            default_value: None,
            primary_key_position: 0,
        });
    }
    cols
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

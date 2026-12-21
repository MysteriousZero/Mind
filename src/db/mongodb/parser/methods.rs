use super::values::expect_doc;
use super::{DEFAULT_FIND_LIMIT, MongoCommand};
use crate::db::error::{DbError, DbResult};
use mongodb::bson::Bson;

pub(super) fn build_collection_method(
    collection: &str,
    method: &str,
    args: &[Bson],
    offset: Option<usize>,
) -> DbResult<MongoCommand> {
    match method {
        "find" => {
            if args.len() > 2 {
                return Err(DbError::SqlInput {
                    message: "`find()` accepts at most 2 arguments: `(filter, projection)`.".into(),
                    offset,
                });
            }
            let filter = args
                .first()
                .map(|v| expect_doc(v, "find filter"))
                .transpose()?
                .unwrap_or_default();
            let projection = args
                .get(1)
                .map(|v| expect_doc(v, "find projection"))
                .transpose()?;
            Ok(MongoCommand::Find {
                collection: collection.to_string(),
                filter,
                projection,
                sort: None,
                skip: None,
                limit: DEFAULT_FIND_LIMIT,
            })
        }
        "findOne" => {
            if args.len() > 2 {
                return Err(DbError::SqlInput {
                    message: "`findOne()` accepts at most 2 arguments: `(filter, projection)`."
                        .into(),
                    offset,
                });
            }
            let filter = args
                .first()
                .map(|v| expect_doc(v, "findOne filter"))
                .transpose()?
                .unwrap_or_default();
            let projection = args
                .get(1)
                .map(|v| expect_doc(v, "findOne projection"))
                .transpose()?;
            Ok(MongoCommand::Find {
                collection: collection.to_string(),
                filter,
                projection,
                sort: None,
                skip: None,
                limit: 1,
            })
        }
        "countDocuments" => {
            if args.len() > 1 {
                return Err(DbError::SqlInput {
                    message: "`countDocuments()` accepts at most 1 filter document.".into(),
                    offset,
                });
            }
            let filter = args
                .first()
                .map(|v| expect_doc(v, "countDocuments"))
                .transpose()?
                .unwrap_or_default();
            Ok(MongoCommand::Count {
                collection: collection.to_string(),
                filter,
            })
        }
        "estimatedDocumentCount" => {
            if !args.is_empty() {
                return Err(DbError::SqlInput {
                    message: "`estimatedDocumentCount()` takes no arguments.".into(),
                    offset,
                });
            }
            Ok(MongoCommand::EstimatedCount {
                collection: collection.to_string(),
            })
        }
        "distinct" => {
            let Some(Bson::String(field)) = args.first() else {
                return Err(DbError::SqlInput {
                    message: "`distinct(field, filter?)` requires a string field name.".into(),
                    offset,
                });
            };
            if args.len() > 2 {
                return Err(DbError::SqlInput {
                    message: "`distinct()` accepts at most 2 arguments: `(field, filter)`.".into(),
                    offset,
                });
            }
            let filter = args
                .get(1)
                .map(|v| expect_doc(v, "distinct filter"))
                .transpose()?
                .unwrap_or_default();
            Ok(MongoCommand::Distinct {
                collection: collection.to_string(),
                field: field.clone(),
                filter,
            })
        }
        "aggregate" => {
            if args.len() != 1 {
                return Err(DbError::SqlInput {
                    message: "`aggregate(pipeline)` expects 1 array of stage documents.".into(),
                    offset,
                });
            }
            let arr = args[0].as_array().ok_or_else(|| DbError::SqlInput {
                message: "`aggregate()` requires a pipeline array `[ ... ]`.".into(),
                offset,
            })?;
            let pipeline = arr
                .iter()
                .map(|s| expect_doc(s, "aggregate stage"))
                .collect::<DbResult<Vec<_>>>()?;
            Ok(MongoCommand::Aggregate {
                collection: collection.to_string(),
                pipeline,
            })
        }
        "insertOne" => {
            if args.len() != 1 {
                return Err(DbError::SqlInput {
                    message: "`insertOne(doc)` expects 1 document.".into(),
                    offset,
                });
            }
            Ok(MongoCommand::InsertMany {
                collection: collection.to_string(),
                docs: vec![expect_doc(&args[0], "insertOne")?],
            })
        }
        "insertMany" => {
            if args.len() != 1 {
                return Err(DbError::SqlInput {
                    message: "`insertMany(docs)` expects 1 array of documents.".into(),
                    offset,
                });
            }
            let arr = args[0].as_array().ok_or_else(|| DbError::SqlInput {
                message: "`insertMany()` requires an array of documents.".into(),
                offset,
            })?;
            let docs = arr
                .iter()
                .map(|d| expect_doc(d, "insertMany"))
                .collect::<DbResult<Vec<_>>>()?;
            Ok(MongoCommand::InsertMany {
                collection: collection.to_string(),
                docs,
            })
        }
        "updateOne" | "updateMany" => {
            if args.len() != 2 {
                return Err(DbError::SqlInput {
                    message: format!("`{method}(filter, update)` expects 2 document arguments."),
                    offset,
                });
            }
            Ok(MongoCommand::Update {
                collection: collection.to_string(),
                filter: expect_doc(&args[0], "update filter")?,
                update: expect_doc(&args[1], "update spec")?,
                many: method == "updateMany",
            })
        }
        "deleteOne" | "deleteMany" => {
            if args.len() != 1 {
                return Err(DbError::SqlInput {
                    message: format!("`{method}(filter)` expects 1 filter document."),
                    offset,
                });
            }
            Ok(MongoCommand::Delete {
                collection: collection.to_string(),
                filter: expect_doc(&args[0], "delete filter")?,
                many: method == "deleteMany",
            })
        }
        "drop" => {
            if !args.is_empty() {
                return Err(DbError::SqlInput {
                    message: "`drop()` takes no arguments.".into(),
                    offset,
                });
            }
            Ok(MongoCommand::DropCollection {
                name: collection.to_string(),
            })
        }
        "renameCollection" => {
            let Some(Bson::String(new_name)) = args.first() else {
                return Err(DbError::SqlInput {
                    message: "`renameCollection(newName)` requires a string name.".into(),
                    offset,
                });
            };
            Ok(MongoCommand::RenameCollection {
                old_name: collection.to_string(),
                new_name: new_name.clone(),
            })
        }
        "createIndex" => {
            if args.is_empty() || args.len() > 2 {
                return Err(DbError::SqlInput {
                    message: "`createIndex(keys, options?)` expects 1 or 2 document arguments."
                        .into(),
                    offset,
                });
            }
            let keys = expect_doc(&args[0], "createIndex keys")?;
            let options = args
                .get(1)
                .map(|v| expect_doc(v, "createIndex options"))
                .transpose()?
                .unwrap_or_default();
            Ok(MongoCommand::CreateIndex {
                collection: collection.to_string(),
                keys,
                options,
            })
        }
        "dropIndex" => {
            let Some(Bson::String(index_name)) = args.first() else {
                return Err(DbError::SqlInput {
                    message: "`dropIndex(name)` requires an index name string.".into(),
                    offset,
                });
            };
            Ok(MongoCommand::DropIndex {
                collection: collection.to_string(),
                index_name: index_name.clone(),
            })
        }
        other => Err(DbError::SqlInput {
            message: format!("Unsupported MongoDB collection method `{other}`."),
            offset,
        }),
    }
}

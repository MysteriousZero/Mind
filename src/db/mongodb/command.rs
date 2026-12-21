use super::bson_conv::{parse_json_array, parse_json_doc};
use crate::db::error::{DbError, DbResult};
use mongodb::bson::Document;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum MongoCommand {
    ShowDatabases,
    ShowCollections,
    RunCommand(Document),
    Find {
        collection: String,
        filter: Document,
        projection: Option<Document>,
        limit: Option<i64>,
    },
    Count {
        collection: String,
        filter: Document,
    },
    Aggregate {
        collection: String,
        pipeline: Vec<Document>,
    },
    InsertMany {
        collection: String,
        docs: Vec<Document>,
    },
    Update {
        collection: String,
        filter: Document,
        update: Document,
        many: bool,
    },
    Delete {
        collection: String,
        filter: Document,
        many: bool,
    },
}

pub(super) fn parse_mongo_command(raw: &str) -> DbResult<MongoCommand> {
    let trimmed = raw.trim().trim_end_matches(';').trim();
    if trimmed.is_empty() {
        return Err(DbError::SqlInput {
            message: "Empty MongoDB command.".into(),
            offset: Some(0),
        });
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower == "show dbs" || lower == "show databases" {
        return Ok(MongoCommand::ShowDatabases);
    }
    if lower == "show collections" || lower == "show tables" {
        return Ok(MongoCommand::ShowCollections);
    }

    if trimmed.starts_with('{') {
        return Ok(MongoCommand::RunCommand(parse_json_doc(trimmed)?));
    }

    if let Some(rest) = trimmed.strip_prefix("db.") {
        return parse_shell_collection_call(rest);
    }

    Err(DbError::SqlInput {
        message: "Unsupported MongoDB syntax. Use `db.<collection>.find({...})`, `show collections`, or a JSON command `{...}`.".into(),
        offset: Some(0),
    })
}

fn parse_shell_collection_call(rest: &str) -> DbResult<MongoCommand> {
    let open_paren = rest.find('(').ok_or_else(|| DbError::SqlInput {
        message: "Expected `db.<collection>.<method>(...)`.".into(),
        offset: None,
    })?;
    let close_paren = rest.rfind(')').ok_or_else(|| DbError::SqlInput {
        message: "Unclosed `(` in MongoDB command.".into(),
        offset: None,
    })?;
    if close_paren < open_paren {
        return Err(DbError::SqlInput {
            message: "Malformed parentheses in MongoDB command.".into(),
            offset: None,
        });
    }

    let target = &rest[..open_paren];
    let (collection, method) = target.rsplit_once('.').ok_or_else(|| DbError::SqlInput {
        message: "Expected `db.<collection>.<method>(...)`.".into(),
        offset: None,
    })?;
    let collection = collection.trim().trim_matches('"').trim_matches('\'');
    if collection.is_empty() {
        return Err(DbError::SqlInput {
            message: "Collection name cannot be empty.".into(),
            offset: None,
        });
    }
    let args_raw = rest[open_paren + 1..close_paren].trim();

    match method.trim() {
        "find" => {
            let parts = split_top_level_args(args_raw);
            let filter = match parts.first().map(|s| s.trim()).filter(|s| !s.is_empty()) {
                Some(f) => parse_json_doc(f)?,
                None => Document::new(),
            };
            let projection = match parts.get(1).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                Some(p) => Some(parse_json_doc(p)?),
                None => None,
            };
            Ok(MongoCommand::Find {
                collection: collection.to_string(),
                filter,
                projection,
                limit: Some(200),
            })
        }
        "findOne" => {
            let filter = if args_raw.is_empty() {
                Document::new()
            } else {
                parse_json_doc(args_raw)?
            };
            Ok(MongoCommand::Find {
                collection: collection.to_string(),
                filter,
                projection: None,
                limit: Some(1),
            })
        }
        "countDocuments" | "count" => {
            let filter = if args_raw.is_empty() {
                Document::new()
            } else {
                parse_json_doc(args_raw)?
            };
            Ok(MongoCommand::Count {
                collection: collection.to_string(),
                filter,
            })
        }
        "aggregate" => {
            let pipeline = if args_raw.is_empty() {
                Vec::new()
            } else {
                parse_json_array(args_raw)?
            };
            Ok(MongoCommand::Aggregate {
                collection: collection.to_string(),
                pipeline,
            })
        }
        "insertOne" => Ok(MongoCommand::InsertMany {
            collection: collection.to_string(),
            docs: vec![parse_json_doc(args_raw)?],
        }),
        "insertMany" => Ok(MongoCommand::InsertMany {
            collection: collection.to_string(),
            docs: parse_json_array(args_raw)?,
        }),
        "updateOne" | "updateMany" => {
            let parts = split_top_level_args(args_raw);
            if parts.len() < 2 {
                return Err(DbError::SqlInput {
                    message: format!("`{method}` requires `(filter, update)` arguments."),
                    offset: None,
                });
            }
            Ok(MongoCommand::Update {
                collection: collection.to_string(),
                filter: parse_json_doc(parts[0])?,
                update: parse_json_doc(parts[1])?,
                many: method.trim() == "updateMany",
            })
        }
        "deleteOne" | "deleteMany" => {
            let filter = if args_raw.is_empty() {
                Document::new()
            } else {
                parse_json_doc(args_raw)?
            };
            Ok(MongoCommand::Delete {
                collection: collection.to_string(),
                filter,
                many: method.trim() == "deleteMany",
            })
        }
        other => Err(DbError::SqlInput {
            message: format!("Unsupported MongoDB collection method `{other}`."),
            offset: None,
        }),
    }
}

fn split_top_level_args(raw: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut in_str = false;
    let mut escaped = false;
    let mut start = 0usize;

    for (idx, ch) in raw.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_str {
            if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '{' | '[' | '(' => depth += 1,
            '}' | ']' | ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(&raw[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    if start < raw.len() {
        parts.push(&raw[start..]);
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mongo_shell_and_json_commands() {
        assert_eq!(
            parse_mongo_command("show collections;").unwrap(),
            MongoCommand::ShowCollections
        );
        assert!(matches!(
            parse_mongo_command(r#"db.users.find({"active": true}, {"name": 1})"#).unwrap(),
            MongoCommand::Find { collection, .. } if collection == "users"
        ));
        assert!(matches!(
            parse_mongo_command(r#"db.orders.aggregate([{"$match": {"total": {"$gt": 10}}}])"#)
                .unwrap(),
            MongoCommand::Aggregate { collection, pipeline } if collection == "orders" && pipeline.len() == 1
        ));
        assert!(matches!(
            parse_mongo_command(r#"db.users.updateOne({"_id": "1"}, {"$set": {"name": "A"}})"#)
                .unwrap(),
            MongoCommand::Update { many: false, .. }
        ));
        assert!(matches!(
            parse_mongo_command(r#"{"ping": 1}"#).unwrap(),
            MongoCommand::RunCommand(_)
        ));
    }
}

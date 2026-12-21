use super::parser_lex::{MqlToken, MqlTokenKind, tokenize_mql};
use crate::db::error::{DbError, DbResult};
use mongodb::bson::{Bson, DateTime, Decimal128, Document, Regex, Timestamp, oid::ObjectId};
use std::str::FromStr;

pub(super) const DEFAULT_FIND_LIMIT: i64 = 200;
pub(super) const MAX_FIND_LIMIT: i64 = 5000;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum MongoCommand {
    ShowDatabases,
    ShowCollections,
    RunCommand {
        command: Document,
        admin: bool,
    },
    Find {
        collection: String,
        filter: Document,
        projection: Option<Document>,
        sort: Option<Document>,
        skip: Option<u64>,
        limit: i64,
    },
    Count {
        collection: String,
        filter: Document,
    },
    EstimatedCount {
        collection: String,
    },
    Distinct {
        collection: String,
        field: String,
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
    Explain {
        verbosity: String,
        inner: Box<MongoCommand>,
    },
    CreateCollection {
        name: String,
        options: Document,
    },
    DropCollection {
        name: String,
    },
    RenameCollection {
        old_name: String,
        new_name: String,
    },
    CreateIndex {
        collection: String,
        keys: Document,
        options: Document,
    },
    DropIndex {
        collection: String,
        index_name: String,
    },
}

pub fn parse_mql_diagnostic(raw: &str) -> Result<(), (usize, String)> {
    match parse_mongo_command(raw) {
        Ok(_) => Ok(()),
        Err(DbError::SqlInput { message, offset }) => Err((offset.unwrap_or(0), message)),
        Err(other) => Err((0, other.to_string())),
    }
}

pub(super) fn parse_mongo_command(raw: &str) -> DbResult<MongoCommand> {
    let tokens = tokenize_mql(raw)?;
    let mut p = Parser {
        tokens: &tokens,
        pos: 0,
    };
    p.skip_semicolons();
    let Some(first) = p.peek() else {
        return Err(DbError::SqlInput {
            message: "Empty MongoDB command.".into(),
            offset: Some(0),
        });
    };

    let cmd = match &first.kind {
        MqlTokenKind::LBrace => {
            let doc = p.parse_document()?;
            MongoCommand::RunCommand {
                command: doc,
                admin: false,
            }
        }
        MqlTokenKind::Ident(word) if word.eq_ignore_ascii_case("show") => {
            p.advance();
            let target = p.expect_ident("Expected `databases` or `collections` after `show`.")?;
            match target.to_ascii_lowercase().as_str() {
                "dbs" | "databases" => MongoCommand::ShowDatabases,
                "collections" | "tables" => MongoCommand::ShowCollections,
                other => {
                    return Err(DbError::SqlInput {
                        message: format!(
                            "Unsupported `show {other}`. Use `show dbs` or `show collections`."
                        ),
                        offset: p.last_offset(),
                    });
                }
            }
        }
        MqlTokenKind::Ident(word) if word == "db" => {
            p.advance();
            p.expect(MqlTokenKind::Dot, "Expected `.` after `db`.")?;
            let first_member = p.expect_member_name()?;
            if p.peek_is(&MqlTokenKind::LParen) {
                match first_member.as_str() {
                    "runCommand" | "adminCommand" => {
                        let args = p.parse_call_args()?;
                        if args.len() != 1 {
                            return Err(DbError::SqlInput {
                                message: format!(
                                    "`db.{first_member}(...)` expects 1 document argument."
                                ),
                                offset: p.last_offset(),
                            });
                        }
                        MongoCommand::RunCommand {
                            command: expect_doc(&args[0], first_member.as_str())?,
                            admin: first_member == "adminCommand",
                        }
                    }
                    "createCollection" => {
                        let args = p.parse_call_args()?;
                        let Some(Bson::String(name)) = args.first() else {
                            return Err(DbError::SqlInput {
                                message: "`db.createCollection(name, options?)` requires a collection name string.".into(),
                                offset: p.last_offset(),
                            });
                        };
                        let options = args
                            .get(1)
                            .map(|v| expect_doc(v, "createCollection options"))
                            .transpose()?
                            .unwrap_or_default();
                        MongoCommand::CreateCollection {
                            name: name.clone(),
                            options,
                        }
                    }
                    other => {
                        return Err(DbError::SqlInput {
                            message: format!(
                                "Unsupported `db.{other}(...)`. Use `db.runCommand({{...}})` or `db.<collection>.<method>(...)`."
                            ),
                            offset: p.last_offset(),
                        });
                    }
                }
            } else {
                p.parse_collection_chain(&first_member)?
            }
        }
        _ => {
            return Err(DbError::SqlInput {
                message: "Unsupported MongoDB syntax. Use `db.<collection>.find({...})`, `db.runCommand({...})`, `show collections`, or `{...}`.".into(),
                offset: Some(first.offset),
            });
        }
    };

    p.skip_semicolons();
    if let Some(extra) = p.peek() {
        return Err(DbError::SqlInput {
            message: "Unexpected trailing tokens after MongoDB command.".into(),
            offset: Some(extra.offset),
        });
    }
    Ok(cmd)
}

struct Parser<'a> {
    tokens: &'a [MqlToken],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&'a MqlToken> {
        self.tokens.get(self.pos)
    }

    fn peek_is(&self, kind: &MqlTokenKind) -> bool {
        self.peek().is_some_and(|t| &t.kind == kind)
    }

    fn advance(&mut self) -> Option<&'a MqlToken> {
        let tok = self.tokens.get(self.pos);
        if tok.is_some() {
            self.pos += 1;
        }
        tok
    }

    fn last_offset(&self) -> Option<usize> {
        self.tokens
            .get(self.pos.saturating_sub(1))
            .or_else(|| self.tokens.last())
            .map(|t| t.offset)
    }

    fn skip_semicolons(&mut self) {
        while self.peek_is(&MqlTokenKind::Semicolon) {
            self.advance();
        }
    }

    fn expect(&mut self, expected: MqlTokenKind, msg: &str) -> DbResult<()> {
        let Some(tok) = self.advance() else {
            return Err(DbError::SqlInput {
                message: msg.into(),
                offset: self.last_offset(),
            });
        };
        if tok.kind == expected {
            Ok(())
        } else {
            Err(DbError::SqlInput {
                message: msg.into(),
                offset: Some(tok.offset),
            })
        }
    }

    fn expect_ident(&mut self, msg: &str) -> DbResult<String> {
        let Some(tok) = self.advance() else {
            return Err(DbError::SqlInput {
                message: msg.into(),
                offset: self.last_offset(),
            });
        };
        match &tok.kind {
            MqlTokenKind::Ident(s) => Ok(s.clone()),
            _ => Err(DbError::SqlInput {
                message: msg.into(),
                offset: Some(tok.offset),
            }),
        }
    }

    fn expect_member_name(&mut self) -> DbResult<String> {
        let Some(tok) = self.advance() else {
            return Err(DbError::SqlInput {
                message: "Expected collection or method name.".into(),
                offset: self.last_offset(),
            });
        };
        match &tok.kind {
            MqlTokenKind::Ident(s) | MqlTokenKind::String(s) => Ok(s.clone()),
            _ => Err(DbError::SqlInput {
                message: "Expected collection or method name.".into(),
                offset: Some(tok.offset),
            }),
        }
    }

    fn parse_collection_chain(&mut self, collection: &str) -> DbResult<MongoCommand> {
        self.expect(MqlTokenKind::Dot, "Expected `.` after collection name.")?;
        let method = self.expect_ident("Expected collection method name.")?;

        if method == "explain" {
            let args = self.parse_call_args()?;
            if args.len() > 1 {
                return Err(DbError::SqlInput {
                    message: "`explain()` accepts at most 1 verbosity string argument.".into(),
                    offset: self.last_offset(),
                });
            }
            let verbosity = match args.first() {
                Some(Bson::String(v)) => v.clone(),
                Some(_) => {
                    return Err(DbError::SqlInput {
                        message:
                            "`explain()` verbosity must be a string (e.g. \"executionStats\")."
                                .into(),
                        offset: self.last_offset(),
                    });
                }
                None => "executionStats".to_string(),
            };
            let inner = self.parse_collection_chain(collection)?;
            return Ok(MongoCommand::Explain {
                verbosity,
                inner: Box::new(inner),
            });
        }

        let args = self.parse_call_args()?;
        let mut cmd = build_collection_method(collection, &method, &args, self.last_offset())?;

        while self.peek_is(&MqlTokenKind::Dot) {
            self.advance();
            let mod_name = self.expect_ident("Expected chained cursor modifier name.")?;
            let mod_args = self.parse_call_args()?;
            apply_chain_modifier(&mut cmd, &mod_name, &mod_args, self.last_offset())?;
        }
        Ok(cmd)
    }

    fn parse_call_args(&mut self) -> DbResult<Vec<Bson>> {
        self.expect(MqlTokenKind::LParen, "Expected `(` for method arguments.")?;
        let mut args = Vec::new();
        while !self.peek_is(&MqlTokenKind::RParen) {
            if self.peek().is_none() {
                return Err(DbError::SqlInput {
                    message: "Unclosed `(` in method call.".into(),
                    offset: self.last_offset(),
                });
            }
            args.push(self.parse_bson_value()?);
            if self.peek_is(&MqlTokenKind::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        self.expect(MqlTokenKind::RParen, "Expected `)` after method arguments.")?;
        Ok(args)
    }

    fn parse_bson_value(&mut self) -> DbResult<Bson> {
        let Some(tok) = self.peek() else {
            return Err(DbError::SqlInput {
                message: "Unexpected end of MongoDB value.".into(),
                offset: self.last_offset(),
            });
        };
        match &tok.kind {
            MqlTokenKind::LBrace => Ok(Bson::Document(self.parse_document()?)),
            MqlTokenKind::LBracket => Ok(Bson::Array(self.parse_array()?)),
            MqlTokenKind::String(s) => {
                self.advance();
                Ok(Bson::String(s.clone()))
            }
            MqlTokenKind::Regex(pat, opts) => {
                self.advance();
                Ok(Bson::RegularExpression(Regex {
                    pattern: pat.clone(),
                    options: opts.clone(),
                }))
            }
            MqlTokenKind::Int(n) => {
                self.advance();
                if let Ok(i) = i32::try_from(*n) {
                    Ok(Bson::Int32(i))
                } else {
                    Ok(Bson::Int64(*n))
                }
            }
            MqlTokenKind::Float(f) => {
                self.advance();
                Ok(Bson::Double(*f))
            }
            MqlTokenKind::Bool(b) => {
                self.advance();
                Ok(Bson::Boolean(*b))
            }
            MqlTokenKind::Null => {
                self.advance();
                Ok(Bson::Null)
            }
            MqlTokenKind::Ident(ctor) => self.parse_bson_constructor(ctor),
            _ => Err(DbError::SqlInput {
                message: "Expected a BSON/JSON value.".into(),
                offset: Some(tok.offset),
            }),
        }
    }

    fn parse_bson_constructor(&mut self, ctor: &str) -> DbResult<Bson> {
        let offset = self.peek().map(|t| t.offset);
        self.advance();
        let args = self.parse_call_args()?;
        match ctor {
            "ObjectId" => match args.as_slice() {
                [Bson::String(hex)] => {
                    ObjectId::parse_str(hex)
                        .map(Bson::ObjectId)
                        .map_err(|_| DbError::SqlInput {
                            message: format!(
                                "Invalid ObjectId('{hex}'): expected 24 hex characters."
                            ),
                            offset,
                        })
                }
                _ => Err(DbError::SqlInput {
                    message: "`ObjectId(...)` expects 1 hex string argument.".into(),
                    offset,
                }),
            },
            "ISODate" | "Date" => {
                match args.as_slice() {
                    [Bson::String(s)] => DateTime::parse_rfc3339_str(s)
                        .map(Bson::DateTime)
                        .map_err(|e| DbError::SqlInput {
                            message: format!("Invalid ISODate('{s}'): {e}"),
                            offset,
                        }),
                    _ => Err(DbError::SqlInput {
                        message: "`ISODate(...)` expects 1 RFC-3339 date string.".into(),
                        offset,
                    }),
                }
            }
            "NumberInt" => match args.as_slice() {
                [Bson::Int32(n)] => Ok(Bson::Int32(*n)),
                [Bson::Int64(n)] => {
                    i32::try_from(*n)
                        .map(Bson::Int32)
                        .map_err(|_| DbError::SqlInput {
                            message: "NumberInt out of 32-bit range.".into(),
                            offset,
                        })
                }
                [Bson::String(s)] => {
                    s.trim()
                        .parse::<i32>()
                        .map(Bson::Int32)
                        .map_err(|_| DbError::SqlInput {
                            message: format!("Invalid NumberInt('{s}')."),
                            offset,
                        })
                }
                _ => Err(DbError::SqlInput {
                    message: "`NumberInt(...)` expects 1 integer or numeric string.".into(),
                    offset,
                }),
            },
            "NumberLong" => match args.as_slice() {
                [Bson::Int32(n)] => Ok(Bson::Int64(i64::from(*n))),
                [Bson::Int64(n)] => Ok(Bson::Int64(*n)),
                [Bson::String(s)] => {
                    s.trim()
                        .parse::<i64>()
                        .map(Bson::Int64)
                        .map_err(|_| DbError::SqlInput {
                            message: format!("Invalid NumberLong('{s}')."),
                            offset,
                        })
                }
                _ => Err(DbError::SqlInput {
                    message: "`NumberLong(...)` expects 1 integer or numeric string.".into(),
                    offset,
                }),
            },
            "NumberDecimal" => match args.as_slice() {
                [Bson::String(s)] => Decimal128::from_str(s.trim())
                    .map(Bson::Decimal128)
                    .map_err(|_| DbError::SqlInput {
                        message: format!("Invalid NumberDecimal('{s}')."),
                        offset,
                    }),
                _ => Err(DbError::SqlInput {
                    message: "`NumberDecimal(...)` expects 1 numeric string.".into(),
                    offset,
                }),
            },
            "Timestamp" => match args.as_slice() {
                [Bson::Int32(t), Bson::Int32(i)] if *t >= 0 && *i >= 0 => {
                    Ok(Bson::Timestamp(Timestamp {
                        time: *t as u32,
                        increment: *i as u32,
                    }))
                }
                _ => Err(DbError::SqlInput {
                    message: "`Timestamp(t, i)` expects 2 non-negative integers.".into(),
                    offset,
                }),
            },
            "MinKey" if args.is_empty() => Ok(Bson::MinKey),
            "MaxKey" if args.is_empty() => Ok(Bson::MaxKey),
            other => Err(DbError::SqlInput {
                message: format!("Unsupported MQL helper `{other}(...)`."),
                offset,
            }),
        }
    }

    fn parse_document(&mut self) -> DbResult<Document> {
        self.expect(MqlTokenKind::LBrace, "Expected `{`.")?;
        let mut doc = Document::new();
        while !self.peek_is(&MqlTokenKind::RBrace) {
            let Some(key_tok) = self.advance() else {
                return Err(DbError::SqlInput {
                    message: "Unclosed `{` in document.".into(),
                    offset: self.last_offset(),
                });
            };
            let key = match &key_tok.kind {
                MqlTokenKind::Ident(k) | MqlTokenKind::String(k) => k.clone(),
                _ => {
                    return Err(DbError::SqlInput {
                        message: "Expected object key name.".into(),
                        offset: Some(key_tok.offset),
                    });
                }
            };
            self.expect(MqlTokenKind::Colon, "Expected `:` after object key.")?;
            let val = self.parse_bson_value()?;
            doc.insert(key, val);
            if self.peek_is(&MqlTokenKind::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        self.expect(MqlTokenKind::RBrace, "Expected `}` to close document.")?;
        Ok(doc)
    }

    fn parse_array(&mut self) -> DbResult<Vec<Bson>> {
        self.expect(MqlTokenKind::LBracket, "Expected `[`.")?;
        let mut items = Vec::new();
        while !self.peek_is(&MqlTokenKind::RBracket) {
            if self.peek().is_none() {
                return Err(DbError::SqlInput {
                    message: "Unclosed `[` in array.".into(),
                    offset: self.last_offset(),
                });
            }
            items.push(self.parse_bson_value()?);
            if self.peek_is(&MqlTokenKind::Comma) {
                self.advance();
            } else {
                break;
            }
        }
        self.expect(MqlTokenKind::RBracket, "Expected `]` to close array.")?;
        Ok(items)
    }
}

fn expect_doc(val: &Bson, ctx: &str) -> DbResult<Document> {
    val.as_document().cloned().ok_or_else(|| DbError::SqlInput {
        message: format!("Expected a document `{{ ... }}` for `{ctx}`."),
        offset: None,
    })
}

fn build_collection_method(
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

fn apply_chain_modifier(
    cmd: &mut MongoCommand,
    modifier: &str,
    args: &[Bson],
    offset: Option<usize>,
) -> DbResult<()> {
    let MongoCommand::Find {
        sort, skip, limit, ..
    } = cmd
    else {
        return Err(DbError::SqlInput {
            message: format!("Modifier `.{modifier}()` is only supported on `find()`."),
            offset,
        });
    };
    match modifier {
        "sort" => {
            if args.len() != 1 {
                return Err(DbError::SqlInput {
                    message: "`.sort({...})` expects 1 sort document.".into(),
                    offset,
                });
            }
            *sort = Some(expect_doc(&args[0], "sort")?);
        }
        "limit" => {
            let n = match args {
                [Bson::Int32(n)] => i64::from(*n),
                [Bson::Int64(n)] => *n,
                _ => {
                    return Err(DbError::SqlInput {
                        message: "`.limit(n)` expects 1 integer argument.".into(),
                        offset,
                    });
                }
            };
            if n <= 0 || n > MAX_FIND_LIMIT {
                return Err(DbError::SqlInput {
                    message: format!("`.limit(n)` must be between 1 and {MAX_FIND_LIMIT}."),
                    offset,
                });
            }
            *limit = n;
        }
        "skip" => {
            let n = match args {
                [Bson::Int32(n)] if *n >= 0 => *n as u64,
                [Bson::Int64(n)] if *n >= 0 => *n as u64,
                _ => {
                    return Err(DbError::SqlInput {
                        message: "`.skip(n)` expects 1 non-negative integer argument.".into(),
                        offset,
                    });
                }
            };
            *skip = Some(n);
        }
        other => {
            return Err(DbError::SqlInput {
                message: format!("Unsupported cursor modifier `.{other}()`."),
                offset,
            });
        }
    }
    Ok(())
}

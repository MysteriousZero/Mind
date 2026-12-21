mod methods;
mod modifiers;
mod values;

use self::methods::build_collection_method;
use self::modifiers::apply_chain_modifier;
use self::values::expect_doc;
use super::parser_lex::{MqlToken, MqlTokenKind, tokenize_mql};
use crate::db::error::{DbError, DbResult};
use mongodb::bson::{Bson, Document};

pub(in crate::db::mongodb) const DEFAULT_FIND_LIMIT: i64 = 200;
pub(in crate::db::mongodb) const MAX_FIND_LIMIT: i64 = 5000;

#[derive(Debug, Clone, PartialEq)]
pub(in crate::db::mongodb) enum MongoCommand {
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

pub(in crate::db::mongodb) fn parse_mongo_command(raw: &str) -> DbResult<MongoCommand> {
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

pub(super) struct Parser<'a> {
    tokens: &'a [MqlToken],
    pos: usize,
}

impl<'a> Parser<'a> {
    pub(super) fn peek(&self) -> Option<&'a MqlToken> {
        self.tokens.get(self.pos)
    }

    pub(super) fn peek_is(&self, kind: &MqlTokenKind) -> bool {
        self.peek().is_some_and(|t| &t.kind == kind)
    }

    pub(super) fn advance(&mut self) -> Option<&'a MqlToken> {
        let tok = self.tokens.get(self.pos);
        if tok.is_some() {
            self.pos += 1;
        }
        tok
    }

    pub(super) fn last_offset(&self) -> Option<usize> {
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

    pub(super) fn expect(&mut self, expected: MqlTokenKind, msg: &str) -> DbResult<()> {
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
}

use super::super::parser_lex::MqlTokenKind;
use super::Parser;
use crate::db::error::{DbError, DbResult};
use mongodb::bson::{Bson, DateTime, Decimal128, Document, Regex, Timestamp, oid::ObjectId};
use std::str::FromStr;

impl<'a> Parser<'a> {
    pub(super) fn parse_call_args(&mut self) -> DbResult<Vec<Bson>> {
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

    pub(super) fn parse_bson_value(&mut self) -> DbResult<Bson> {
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

    pub(super) fn parse_document(&mut self) -> DbResult<Document> {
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

pub(super) fn expect_doc(val: &Bson, ctx: &str) -> DbResult<Document> {
    val.as_document().cloned().ok_or_else(|| DbError::SqlInput {
        message: format!("Expected a document `{{ ... }}` for `{ctx}`."),
        offset: None,
    })
}

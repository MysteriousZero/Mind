use super::values::expect_doc;
use super::{MAX_FIND_LIMIT, MongoCommand};
use crate::db::error::{DbError, DbResult};
use mongodb::bson::Bson;

pub(super) fn apply_chain_modifier(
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

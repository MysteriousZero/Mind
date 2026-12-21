mod mysql;
mod postgres;
mod postgres_funcs;
mod sqlite;

use super::dialect::{SqlDialect, SqlDialectConfig};

pub fn config_for(dialect: SqlDialect) -> &'static SqlDialectConfig {
    match dialect {
        SqlDialect::Sqlite => &sqlite::SQLITE_CONFIG,
        SqlDialect::PostgreSql => &postgres::POSTGRES_CONFIG,
        SqlDialect::MySql => &mysql::MYSQL_CONFIG,
    }
}

fn is_common_sql_keyword(upper: &str) -> bool {
    matches!(
        upper,
        "SELECT"
            | "DISTINCT"
            | "FROM"
            | "WHERE"
            | "AND"
            | "OR"
            | "NOT"
            | "IN"
            | "IS"
            | "NULL"
            | "AS"
            | "ON"
            | "USING"
            | "JOIN"
            | "INNER"
            | "LEFT"
            | "RIGHT"
            | "FULL"
            | "OUTER"
            | "CROSS"
            | "NATURAL"
            | "GROUP"
            | "BY"
            | "HAVING"
            | "ORDER"
            | "ASC"
            | "DESC"
            | "LIMIT"
            | "OFFSET"
            | "UNION"
            | "ALL"
            | "INTERSECT"
            | "EXCEPT"
            | "INSERT"
            | "INTO"
            | "VALUES"
            | "UPDATE"
            | "SET"
            | "DELETE"
            | "CREATE"
            | "TEMP"
            | "TEMPORARY"
            | "TABLE"
            | "VIEW"
            | "INDEX"
            | "TRIGGER"
            | "UNIQUE"
            | "IF"
            | "EXISTS"
            | "PRIMARY"
            | "KEY"
            | "FOREIGN"
            | "REFERENCES"
            | "DEFAULT"
            | "CHECK"
            | "CONSTRAINT"
            | "CASCADE"
            | "RESTRICT"
            | "ALTER"
            | "ADD"
            | "COLUMN"
            | "RENAME"
            | "TO"
            | "DROP"
            | "BEGIN"
            | "COMMIT"
            | "ROLLBACK"
            | "TRANSACTION"
            | "CASE"
            | "WHEN"
            | "THEN"
            | "ELSE"
            | "END"
            | "BETWEEN"
            | "LIKE"
            | "CAST"
            | "WITH"
            | "RECURSIVE"
            | "INTEGER"
            | "TEXT"
            | "NUMERIC"
            | "TRUE"
            | "FALSE"
            | "RETURNING"
            | "EXPLAIN"
            | "CONFLICT"
            | "DO"
            | "NOTHING"
            | "VACUUM"
            | "ANALYZE"
            | "ESCAPE"
            | "BEFORE"
            | "AFTER"
            | "INSTEAD"
            | "OF"
            | "FOR"
            | "EACH"
            | "ROW"
            | "REPLACE"
            | "BOOLEAN"
            | "VARCHAR"
            | "INT"
            | "ANY"
    )
}

pub fn is_sql_keyword_for(dialect: SqlDialect, upper: &str) -> bool {
    if is_common_sql_keyword(upper) {
        return true;
    }

    match dialect {
        SqlDialect::Sqlite => sqlite::is_sqlite_keyword(upper),
        SqlDialect::PostgreSql => postgres::is_postgres_keyword(upper),
        SqlDialect::MySql => mysql::is_mysql_keyword(upper),
    }
}

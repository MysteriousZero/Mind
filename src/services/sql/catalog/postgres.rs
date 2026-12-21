use super::super::dialect::{SqlDialect, SqlDialectConfig};
use super::postgres_funcs::POSTGRES_FUNCTIONS;

pub const POSTGRES_KEYWORDS: &[&str] = &[
    "SELECT",
    "DISTINCT",
    "DISTINCT ON",
    "FROM",
    "WHERE",
    "AND",
    "OR",
    "NOT",
    "IN",
    "EXISTS",
    "BETWEEN",
    "LIKE",
    "ILIKE",
    "SIMILAR TO",
    "ANY",
    "IS",
    "NULL",
    "IS NULL",
    "IS NOT NULL",
    "AS",
    "JOIN",
    "INNER JOIN",
    "LEFT JOIN",
    "RIGHT JOIN",
    "FULL JOIN",
    "CROSS JOIN",
    "LATERAL",
    "ON",
    "USING",
    "GROUP BY",
    "HAVING",
    "ORDER BY",
    "ASC",
    "DESC",
    "NULLS FIRST",
    "NULLS LAST",
    "LIMIT",
    "OFFSET",
    "FETCH FIRST",
    "UNION",
    "UNION ALL",
    "INTERSECT",
    "EXCEPT",
    "WITH",
    "RECURSIVE",
    "CASE",
    "WHEN",
    "THEN",
    "ELSE",
    "END",
    "CAST",
    "INSERT INTO",
    "VALUES",
    "ON CONFLICT",
    "DO UPDATE SET",
    "DO NOTHING",
    "UPDATE",
    "SET",
    "DELETE FROM",
    "TRUNCATE TABLE",
    "RETURNING",
    "CREATE TABLE",
    "IF NOT EXISTS",
    "CREATE VIEW",
    "CREATE MATERIALIZED VIEW",
    "CREATE INDEX",
    "CREATE OR REPLACE FUNCTION",
    "DROP TABLE",
    "DROP VIEW",
    "DROP INDEX",
    "ALTER TABLE",
    "ADD COLUMN",
    "RENAME TO",
    "PRIMARY KEY",
    "FOREIGN KEY",
    "REFERENCES",
    "GENERATED ALWAYS AS IDENTITY",
    "UNIQUE",
    "CHECK",
    "DEFAULT",
    "EXPLAIN",
    "EXPLAIN ANALYZE",
    "BEGIN",
    "COMMIT",
    "ROLLBACK",
    "VACUUM",
    "ANALYZE",
    "REINDEX",
    "INTEGER",
    "INT",
    "INT2",
    "INT4",
    "INT8",
    "BIGINT",
    "SMALLINT",
    "SERIAL",
    "BIGSERIAL",
    "SMALLSERIAL",
    "TEXT",
    "VARCHAR",
    "CHAR",
    "CHARACTER VARYING",
    "BOOLEAN",
    "BOOL",
    "NUMERIC",
    "DECIMAL",
    "REAL",
    "FLOAT",
    "FLOAT4",
    "FLOAT8",
    "DOUBLE PRECISION",
    "UUID",
    "JSONB",
    "JSON",
    "TIMESTAMPTZ",
    "TIMESTAMP",
    "TIMETZ",
    "TIME",
    "DATE",
    "INTERVAL",
    "BYTEA",
    "INET",
    "CIDR",
    "MACADDR",
    "MONEY",
    "TSVECTOR",
    "TSQUERY",
    "XML",
    "CITEXT",
    "TRUE",
    "FALSE",
];

pub const POSTGRES_STATEMENT_START_KEYWORDS: &[&str] = &[
    "SELECT",
    "WITH",
    "INSERT INTO",
    "UPDATE",
    "DELETE FROM",
    "TRUNCATE TABLE",
    "CREATE TABLE",
    "CREATE VIEW",
    "CREATE MATERIALIZED VIEW",
    "CREATE INDEX",
    "CREATE OR REPLACE FUNCTION",
    "DO",
    "ALTER TABLE",
    "DROP TABLE",
    "EXPLAIN ANALYZE",
    "EXPLAIN",
    "BEGIN",
    "COMMIT",
    "ROLLBACK",
    "VACUUM",
    "ANALYZE",
    "REINDEX",
];

pub const POSTGRES_POST_TABLE_CLAUSES: &[&str] = &[
    "WHERE",
    "JOIN",
    "INNER JOIN",
    "LEFT JOIN",
    "RIGHT JOIN",
    "FULL JOIN",
    "CROSS JOIN",
    "ON",
    "USING",
    "GROUP BY",
    "HAVING",
    "ORDER BY",
    "LIMIT",
    "OFFSET",
    "AS",
    "SET",
    "VALUES",
    "RETURNING",
    "ON CONFLICT",
    "UNION",
    "UNION ALL",
];

pub const POSTGRES_CONFIG: SqlDialectConfig = SqlDialectConfig {
    dialect: SqlDialect::PostgreSql,
    keywords: POSTGRES_KEYWORDS,
    functions: POSTGRES_FUNCTIONS,
    statement_start_keywords: POSTGRES_STATEMENT_START_KEYWORDS,
    post_table_clauses: POSTGRES_POST_TABLE_CLAUSES,
};

pub fn is_postgres_keyword(upper: &str) -> bool {
    matches!(
        upper,
        "ILIKE"
            | "SIMILAR"
            | "LATERAL"
            | "NULLS"
            | "FIRST"
            | "LAST"
            | "FETCH"
            | "NEXT"
            | "ONLY"
            | "TRUNCATE"
            | "MATERIALIZED"
            | "CONCURRENTLY"
            | "FUNCTION"
            | "PROCEDURE"
            | "RETURNS"
            | "LANGUAGE"
            | "ATOMIC"
            | "GENERATED"
            | "ALWAYS"
            | "IDENTITY"
            | "REINDEX"
            | "INT2"
            | "INT4"
            | "INT8"
            | "BIGINT"
            | "SMALLINT"
            | "SERIAL"
            | "BIGSERIAL"
            | "SMALLSERIAL"
            | "BOOL"
            | "DECIMAL"
            | "REAL"
            | "FLOAT"
            | "FLOAT4"
            | "FLOAT8"
            | "DOUBLE"
            | "PRECISION"
            | "UUID"
            | "JSONB"
            | "JSON"
            | "TIMESTAMPTZ"
            | "TIMESTAMP"
            | "TIMETZ"
            | "TIME"
            | "DATE"
            | "INTERVAL"
            | "BYTEA"
            | "INET"
            | "CIDR"
            | "MACADDR"
            | "MONEY"
            | "TSVECTOR"
            | "TSQUERY"
            | "XML"
            | "CITEXT"
            | "ARRAY"
    )
}

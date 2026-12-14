use super::super::dialect::{FunctionDef, SqlDialect, SqlDialectConfig};

macro_rules! fn_def {
    ($name:expr, $sig:expr, $insert:expr, $back:expr) => {
        FunctionDef {
            name: $name,
            signature: $sig,
            insert_text: $insert,
            cursor_back: $back,
        }
    };
}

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

pub const POSTGRES_FUNCTIONS: &[FunctionDef] = &[
    fn_def!("COUNT", "COUNT(expr)", "COUNT()", 1),
    fn_def!("SUM", "SUM(expr)", "SUM()", 1),
    fn_def!("AVG", "AVG(expr)", "AVG()", 1),
    fn_def!("MIN", "MIN(expr)", "MIN()", 1),
    fn_def!("MAX", "MAX(expr)", "MAX()", 1),
    fn_def!("STRING_AGG", "STRING_AGG(expr, sep)", "STRING_AGG()", 1),
    fn_def!("ARRAY_AGG", "ARRAY_AGG(expr)", "ARRAY_AGG()", 1),
    fn_def!("COALESCE", "COALESCE(a, b, ...)", "COALESCE()", 1),
    fn_def!("NULLIF", "NULLIF(a, b)", "NULLIF()", 1),
    fn_def!("GREATEST", "GREATEST(a, b, ...)", "GREATEST()", 1),
    fn_def!("LEAST", "LEAST(a, b, ...)", "LEAST()", 1),
    fn_def!("LENGTH", "LENGTH(str)", "LENGTH()", 1),
    fn_def!("CHAR_LENGTH", "CHAR_LENGTH(str)", "CHAR_LENGTH()", 1),
    fn_def!("LOWER", "LOWER(str)", "LOWER()", 1),
    fn_def!("UPPER", "UPPER(str)", "UPPER()", 1),
    fn_def!("TRIM", "TRIM(str)", "TRIM()", 1),
    fn_def!("BTRIM", "BTRIM(str, chars)", "BTRIM()", 1),
    fn_def!(
        "SUBSTRING",
        "SUBSTRING(str FROM start FOR len)",
        "SUBSTRING()",
        1
    ),
    fn_def!(
        "SPLIT_PART",
        "SPLIT_PART(str, delim, field)",
        "SPLIT_PART()",
        1
    ),
    fn_def!(
        "REGEXP_REPLACE",
        "REGEXP_REPLACE(str, pattern, repl)",
        "REGEXP_REPLACE()",
        1
    ),
    fn_def!("REPLACE", "REPLACE(str, from, to)", "REPLACE()", 1),
    fn_def!("FORMAT", "FORMAT(fmt, ...)", "FORMAT()", 1),
    fn_def!("ABS", "ABS(num)", "ABS()", 1),
    fn_def!("ROUND", "ROUND(num, digits)", "ROUND()", 1),
    fn_def!("CEIL", "CEIL(num)", "CEIL()", 1),
    fn_def!("FLOOR", "FLOOR(num)", "FLOOR()", 1),
    fn_def!("RANDOM", "RANDOM()", "RANDOM()", 0),
    fn_def!("NOW", "NOW()", "NOW()", 0),
    fn_def!(
        "CURRENT_TIMESTAMP",
        "CURRENT_TIMESTAMP",
        "CURRENT_TIMESTAMP",
        0
    ),
    fn_def!("DATE_TRUNC", "DATE_TRUNC(field, source)", "DATE_TRUNC()", 1),
    fn_def!("EXTRACT", "EXTRACT(field FROM source)", "EXTRACT()", 1),
    fn_def!("AGE", "AGE(ts1, ts2)", "AGE()", 1),
    fn_def!("TO_CHAR", "TO_CHAR(value, fmt)", "TO_CHAR()", 1),
    fn_def!(
        "TO_TIMESTAMP",
        "TO_TIMESTAMP(str, fmt)",
        "TO_TIMESTAMP()",
        1
    ),
    fn_def!(
        "GENERATE_SERIES",
        "GENERATE_SERIES(start, stop, step)",
        "GENERATE_SERIES()",
        1
    ),
    fn_def!("UNNEST", "UNNEST(array)", "UNNEST()", 1),
    fn_def!(
        "JSONB_BUILD_OBJECT",
        "JSONB_BUILD_OBJECT(key, val, ...)",
        "JSONB_BUILD_OBJECT()",
        1
    ),
    fn_def!(
        "JSONB_BUILD_ARRAY",
        "JSONB_BUILD_ARRAY(val, ...)",
        "JSONB_BUILD_ARRAY()",
        1
    ),
    fn_def!("JSONB_AGG", "JSONB_AGG(expr)", "JSONB_AGG()", 1),
    fn_def!(
        "JSONB_EXTRACT_PATH_TEXT",
        "JSONB_EXTRACT_PATH_TEXT(target, ...)",
        "JSONB_EXTRACT_PATH_TEXT()",
        1
    ),
    fn_def!(
        "JSONB_ARRAY_ELEMENTS",
        "JSONB_ARRAY_ELEMENTS(jsonb)",
        "JSONB_ARRAY_ELEMENTS()",
        1
    ),
    fn_def!("JSONB_TYPEOF", "JSONB_TYPEOF(jsonb)", "JSONB_TYPEOF()", 1),
    fn_def!("ROW_NUMBER", "ROW_NUMBER() OVER (...)", "ROW_NUMBER()", 0),
    fn_def!("RANK", "RANK() OVER (...)", "RANK()", 0),
    fn_def!("DENSE_RANK", "DENSE_RANK() OVER (...)", "DENSE_RANK()", 0),
    fn_def!("LAG", "LAG(expr, offset, default)", "LAG()", 1),
    fn_def!("LEAD", "LEAD(expr, offset, default)", "LEAD()", 1),
    fn_def!("FIRST_VALUE", "FIRST_VALUE(expr)", "FIRST_VALUE()", 1),
    fn_def!("LAST_VALUE", "LAST_VALUE(expr)", "LAST_VALUE()", 1),
    fn_def!(
        "GEN_RANDOM_UUID",
        "GEN_RANDOM_UUID()",
        "GEN_RANDOM_UUID()",
        0
    ),
    fn_def!("VERSION", "VERSION()", "VERSION()", 0),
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

mod functions;

use super::super::dialect::{SqlDialect, SqlDialectConfig};
use functions::MYSQL_FUNCTIONS;

pub const MYSQL_KEYWORDS: &[&str] = &[
    "SELECT",
    "DISTINCT",
    "FROM",
    "WHERE",
    "AND",
    "OR",
    "NOT",
    "IN",
    "EXISTS",
    "BETWEEN",
    "LIKE",
    "REGEXP",
    "RLIKE",
    "IS",
    "NULL",
    "IS NULL",
    "IS NOT NULL",
    "AS",
    "JOIN",
    "INNER JOIN",
    "LEFT JOIN",
    "RIGHT JOIN",
    "CROSS JOIN",
    "STRAIGHT_JOIN",
    "ON",
    "USING",
    "GROUP BY",
    "HAVING",
    "ORDER BY",
    "ASC",
    "DESC",
    "LIMIT",
    "OFFSET",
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
    "CONVERT",
    "INSERT INTO",
    "INSERT IGNORE INTO",
    "REPLACE INTO",
    "VALUES",
    "ON DUPLICATE KEY UPDATE",
    "UPDATE",
    "SET",
    "DELETE FROM",
    "TRUNCATE TABLE",
    "CREATE TABLE",
    "CREATE TEMPORARY TABLE",
    "CREATE VIEW",
    "CREATE INDEX",
    "CREATE UNIQUE INDEX",
    "CREATE PROCEDURE",
    "CREATE FUNCTION",
    "CREATE TRIGGER",
    "CREATE DATABASE",
    "IF NOT EXISTS",
    "ALTER TABLE",
    "ADD COLUMN",
    "MODIFY COLUMN",
    "CHANGE COLUMN",
    "DROP COLUMN",
    "DROP TABLE",
    "DROP VIEW",
    "DROP INDEX",
    "DROP DATABASE",
    "RENAME TABLE",
    "PRIMARY KEY",
    "FOREIGN KEY",
    "REFERENCES",
    "UNIQUE",
    "CHECK",
    "DEFAULT",
    "AUTO_INCREMENT",
    "UNSIGNED",
    "ENGINE",
    "CHARSET",
    "COLLATE",
    "COMMENT",
    "INDEX",
    "FULLTEXT",
    "SHOW TABLES",
    "SHOW DATABASES",
    "SHOW COLUMNS FROM",
    "SHOW INDEX FROM",
    "SHOW CREATE TABLE",
    "SHOW FULL PROCESSLIST",
    "SHOW VARIABLES",
    "SHOW STATUS",
    "SHOW",
    "DESCRIBE",
    "DESC",
    "EXPLAIN",
    "EXPLAIN ANALYZE",
    "USE",
    "DATABASE",
    "SCHEMA",
    "ANALYZE TABLE",
    "OPTIMIZE TABLE",
    "CHECK TABLE",
    "REPAIR TABLE",
    "START TRANSACTION",
    "BEGIN",
    "COMMIT",
    "ROLLBACK",
    "SAVEPOINT",
    "RELEASE SAVEPOINT",
    "FOR UPDATE",
    "LOCK TABLES",
    "UNLOCK TABLES",
    "BIGINT",
    "INT",
    "TINYINT",
    "SMALLINT",
    "MEDIUMINT",
    "DECIMAL",
    "FLOAT",
    "DOUBLE",
    "VARCHAR",
    "CHAR",
    "TEXT",
    "MEDIUMTEXT",
    "LONGTEXT",
    "BLOB",
    "LONGBLOB",
    "BOOLEAN",
    "DATE",
    "DATETIME",
    "TIMESTAMP",
    "TIME",
    "YEAR",
    "JSON",
    "ENUM",
    "TRUE",
    "FALSE",
];

pub const MYSQL_STATEMENT_START_KEYWORDS: &[&str] = &[
    "SELECT",
    "WITH",
    "INSERT INTO",
    "REPLACE INTO",
    "UPDATE",
    "DELETE FROM",
    "CREATE TABLE",
    "CREATE VIEW",
    "CREATE INDEX",
    "ALTER TABLE",
    "DROP TABLE",
    "TRUNCATE TABLE",
    "SHOW",
    "DESCRIBE",
    "EXPLAIN",
    "USE",
    "ANALYZE TABLE",
    "OPTIMIZE TABLE",
    "CHECK TABLE",
    "START TRANSACTION",
    "COMMIT",
    "ROLLBACK",
];

pub const MYSQL_POST_TABLE_CLAUSES: &[&str] = &[
    "WHERE",
    "JOIN",
    "INNER JOIN",
    "LEFT JOIN",
    "RIGHT JOIN",
    "CROSS JOIN",
    "STRAIGHT_JOIN",
    "GROUP BY",
    "HAVING",
    "ORDER BY",
    "LIMIT",
    "OFFSET",
    "UNION",
    "UNION ALL",
    "ON DUPLICATE KEY UPDATE",
    "FOR UPDATE",
];

pub const MYSQL_CONFIG: SqlDialectConfig = SqlDialectConfig {
    dialect: SqlDialect::MySql,
    keywords: MYSQL_KEYWORDS,
    functions: MYSQL_FUNCTIONS,
    statement_start_keywords: MYSQL_STATEMENT_START_KEYWORDS,
    post_table_clauses: MYSQL_POST_TABLE_CLAUSES,
};

pub fn is_mysql_keyword(upper: &str) -> bool {
    matches!(
        upper,
        "SHOW"
            | "DESCRIBE"
            | "EXPLAIN"
            | "USE"
            | "DATABASE"
            | "DATABASES"
            | "SCHEMA"
            | "TABLES"
            | "COLUMNS"
            | "AUTO_INCREMENT"
            | "UNSIGNED"
            | "ZEROFILL"
            | "REPLACE"
            | "DUPLICATE"
            | "ENGINE"
            | "CHARSET"
            | "COLLATE"
            | "COMMENT"
            | "FULLTEXT"
            | "SPATIAL"
            | "DEFINER"
            | "DELIMITER"
            | "PROCEDURE"
            | "FUNCTION"
            | "EVENT"
            | "OPTIMIZE"
            | "REPAIR"
            | "TRUNCATE"
            | "START"
            | "LOCK"
            | "UNLOCK"
            | "STRAIGHT_JOIN"
            | "REGEXP"
            | "RLIKE"
            | "IGNORE"
            | "MODIFY"
            | "CHANGE"
            | "BIGINT"
            | "TINYINT"
            | "SMALLINT"
            | "MEDIUMINT"
            | "DECIMAL"
            | "DOUBLE"
            | "DATETIME"
            | "TIMESTAMP"
            | "MEDIUMTEXT"
            | "LONGTEXT"
            | "LONGBLOB"
            | "JSON"
            | "ENUM"
            | "SEPARATOR"
            | "INTERVAL"
    )
}

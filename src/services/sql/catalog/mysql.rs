use super::super::dialect::{FunctionDef, SqlDialect, SqlDialectConfig};
const KEYWORDS: &[&str] = &[
    "SELECT",
    "FROM",
    "WHERE",
    "INSERT INTO",
    "VALUES",
    "UPDATE",
    "SET",
    "DELETE FROM",
    "CREATE TABLE",
    "ALTER TABLE",
    "DROP TABLE",
    "SHOW",
    "DESCRIBE",
    "EXPLAIN",
    "LIMIT",
    "OFFSET",
    "GROUP BY",
    "ORDER BY",
    "HAVING",
    "JOIN",
    "LEFT JOIN",
    "RIGHT JOIN",
    "INNER JOIN",
    "ON",
    "AS",
    "DISTINCT",
    "UNION",
    "WITH",
    "RECURSIVE",
    "PRIMARY KEY",
    "FOREIGN KEY",
    "AUTO_INCREMENT",
    "ENGINE",
    "UNSIGNED",
    "JSON",
    "INDEX",
    "USE",
    "DATABASE",
    "SCHEMA",
    "REPLACE",
    "ON DUPLICATE KEY UPDATE",
];
const FUNCTIONS: &[FunctionDef] = &[
    FunctionDef {
        name: "NOW",
        signature: "NOW()",
        insert_text: "NOW()",
        cursor_back: 0,
    },
    FunctionDef {
        name: "COUNT",
        signature: "COUNT(expr)",
        insert_text: "COUNT()",
        cursor_back: 1,
    },
    FunctionDef {
        name: "CONCAT",
        signature: "CONCAT(value, ...)",
        insert_text: "CONCAT()",
        cursor_back: 1,
    },
    FunctionDef {
        name: "IFNULL",
        signature: "IFNULL(expr, value)",
        insert_text: "IFNULL()",
        cursor_back: 1,
    },
];
const START: &[&str] = &[
    "SELECT", "INSERT", "UPDATE", "DELETE", "CREATE", "ALTER", "DROP", "WITH", "SHOW", "DESCRIBE",
    "EXPLAIN", "USE",
];
const POST: &[&str] = &[
    "WHERE",
    "JOIN",
    "LEFT JOIN",
    "RIGHT JOIN",
    "INNER JOIN",
    "GROUP BY",
    "ORDER BY",
    "LIMIT",
    "UNION",
];
pub const MYSQL_CONFIG: SqlDialectConfig = SqlDialectConfig {
    dialect: SqlDialect::MySql,
    keywords: KEYWORDS,
    functions: FUNCTIONS,
    statement_start_keywords: START,
    post_table_clauses: POST,
};
pub fn is_mysql_keyword(upper: &str) -> bool {
    matches!(
        upper,
        "SHOW"
            | "DESCRIBE"
            | "EXPLAIN"
            | "USE"
            | "DATABASE"
            | "SCHEMA"
            | "AUTO_INCREMENT"
            | "UNSIGNED"
            | "REPLACE"
            | "DUPLICATE"
            | "KEY"
            | "ENGINE"
            | "DELIMITER"
    )
}

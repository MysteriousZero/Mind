use super::super::super::dialect::FunctionDef;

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

pub const MYSQL_FUNCTIONS: &[FunctionDef] = &[
    // Aggregates
    fn_def!("COUNT", "COUNT(expr)", "COUNT()", 1),
    fn_def!("SUM", "SUM(expr)", "SUM()", 1),
    fn_def!("AVG", "AVG(expr)", "AVG()", 1),
    fn_def!("MIN", "MIN(expr)", "MIN()", 1),
    fn_def!("MAX", "MAX(expr)", "MAX()", 1),
    fn_def!(
        "GROUP_CONCAT",
        "GROUP_CONCAT(expr SEPARATOR ', ')",
        "GROUP_CONCAT()",
        1
    ),
    // Strings
    fn_def!("CONCAT", "CONCAT(str1, str2, ...)", "CONCAT()", 1),
    fn_def!("CONCAT_WS", "CONCAT_WS(sep, str1, ...)", "CONCAT_WS()", 1),
    fn_def!("LOWER", "LOWER(str)", "LOWER()", 1),
    fn_def!("UPPER", "UPPER(str)", "UPPER()", 1),
    fn_def!("TRIM", "TRIM(str)", "TRIM()", 1),
    fn_def!("LENGTH", "LENGTH(str)", "LENGTH()", 1),
    fn_def!("CHAR_LENGTH", "CHAR_LENGTH(str)", "CHAR_LENGTH()", 1),
    fn_def!("SUBSTRING", "SUBSTRING(str, pos, len)", "SUBSTRING()", 1),
    fn_def!("REPLACE", "REPLACE(str, from, to)", "REPLACE()", 1),
    fn_def!("LEFT", "LEFT(str, len)", "LEFT()", 1),
    fn_def!("RIGHT", "RIGHT(str, len)", "RIGHT()", 1),
    // Conditionals / Null handling
    fn_def!("IFNULL", "IFNULL(expr, alt_value)", "IFNULL()", 1),
    fn_def!("COALESCE", "COALESCE(val1, val2, ...)", "COALESCE()", 1),
    fn_def!("NULLIF", "NULLIF(expr1, expr2)", "NULLIF()", 1),
    fn_def!("IF", "IF(cond, true_val, false_val)", "IF()", 1),
    // Date / Time
    fn_def!("NOW", "NOW()", "NOW()", 0),
    fn_def!("CURDATE", "CURDATE()", "CURDATE()", 0),
    fn_def!("CURTIME", "CURTIME()", "CURTIME()", 0),
    fn_def!("UTC_TIMESTAMP", "UTC_TIMESTAMP()", "UTC_TIMESTAMP()", 0),
    fn_def!("DATE", "DATE(expr)", "DATE()", 1),
    fn_def!("DATE_FORMAT", "DATE_FORMAT(date, fmt)", "DATE_FORMAT()", 1),
    fn_def!(
        "DATE_ADD",
        "DATE_ADD(date, INTERVAL expr unit)",
        "DATE_ADD()",
        1
    ),
    fn_def!(
        "DATE_SUB",
        "DATE_SUB(date, INTERVAL expr unit)",
        "DATE_SUB()",
        1
    ),
    fn_def!("DATEDIFF", "DATEDIFF(expr1, expr2)", "DATEDIFF()", 1),
    fn_def!(
        "TIMESTAMPDIFF",
        "TIMESTAMPDIFF(unit, start, end)",
        "TIMESTAMPDIFF()",
        1
    ),
    // Math
    fn_def!("ABS", "ABS(x)", "ABS()", 1),
    fn_def!("ROUND", "ROUND(x, d)", "ROUND()", 1),
    fn_def!("FLOOR", "FLOOR(x)", "FLOOR()", 1),
    fn_def!("CEIL", "CEIL(x)", "CEIL()", 1),
    fn_def!("MOD", "MOD(n, m)", "MOD()", 1),
    // JSON
    fn_def!(
        "JSON_EXTRACT",
        "JSON_EXTRACT(doc, path)",
        "JSON_EXTRACT()",
        1
    ),
    fn_def!("JSON_UNQUOTE", "JSON_UNQUOTE(val)", "JSON_UNQUOTE()", 1),
    fn_def!(
        "JSON_OBJECT",
        "JSON_OBJECT(key, val, ...)",
        "JSON_OBJECT()",
        1
    ),
    fn_def!("JSON_ARRAY", "JSON_ARRAY(val1, ...)", "JSON_ARRAY()", 1),
    fn_def!(
        "JSON_CONTAINS",
        "JSON_CONTAINS(target, candidate)",
        "JSON_CONTAINS()",
        1
    ),
    // Conversion / System
    fn_def!("CAST", "CAST(expr AS type)", "CAST()", 1),
    fn_def!("CONVERT", "CONVERT(expr, type)", "CONVERT()", 1),
    fn_def!("LAST_INSERT_ID", "LAST_INSERT_ID()", "LAST_INSERT_ID()", 0),
    fn_def!("ROW_COUNT", "ROW_COUNT()", "ROW_COUNT()", 0),
    fn_def!("DATABASE", "DATABASE()", "DATABASE()", 0),
    fn_def!("VERSION", "VERSION()", "VERSION()", 0),
    fn_def!("USER", "USER()", "USER()", 0),
];

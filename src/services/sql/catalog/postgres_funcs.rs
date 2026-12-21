use super::super::dialect::FunctionDef;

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

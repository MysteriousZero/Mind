use super::*;

#[test]
fn preserves_postgres_range_overlap_operator() {
    let raw = "SELECT * FROM reservations WHERE reservation_period && '[2026-12-15,2026-12-20)'::tsrange;";

    let formatted = format_sql(SqlDialect::PostgreSql, raw);

    assert!(formatted.contains("reservation_period &&"));
    assert!(!formatted.contains("& &"));
}

#[test]
fn formats_select_with_clauses_and_between() {
    let raw = "select id, u.name, count(*) from users u left join orders o on o.user_id = u.id where u.age between 18 and 65 and u.active = 1 order by u.id desc limit 50;";
    let expected = "\
SELECT
    id,
    u.name,
    count(*)
FROM users u
LEFT JOIN orders o ON o.user_id = u.id
WHERE u.age BETWEEN 18 AND 65
    AND u.active = 1
ORDER BY u.id DESC
LIMIT 50;";
    assert_eq!(format_sql(SqlDialect::Sqlite, raw), expected);
}

#[test]
fn formats_create_table_and_preserves_strings_and_comments() {
    let raw = "create table items(id integer primary key, label text not null default 'a;b', price real); -- note";
    let expected = "\
CREATE TABLE items (
    id INTEGER PRIMARY KEY,
    label TEXT NOT NULL DEFAULT 'a;b',
    price REAL
); -- note";
    assert_eq!(format_sql(SqlDialect::Sqlite, raw), expected);
}

#[test]
fn preserves_unary_minus_and_member_names() {
    let raw = "select t.select, -5 from test t where t.val >= -1.5;";
    let expected = "\
SELECT
    t.select,
    -5
FROM test t
WHERE t.val >= -1.5;";
    assert_eq!(format_sql(SqlDialect::Sqlite, raw), expected);
}

#[test]
fn formats_postgres_casts_arrays_json_operators_and_nested_comments() {
    let raw = "/* outer /* inner ; */ */ select u.id::uuid, total::numeric(10, 2), tags[1], tags::text[], payload->>'kind', E'a\\'b;c' from public.\"Users\" u where u.name ilike '%pg%' order by u.id desc;";
    let expected = "\
/* outer /* inner ; */ */ SELECT
    u.id::UUID,
    total::NUMERIC(10, 2),
    tags[1],
    tags::TEXT[],
    payload ->> 'kind',
    E'a\\'b;c'
FROM public.\"Users\" u
WHERE u.name ILIKE '%pg%'
ORDER BY u.id DESC;";
    assert_eq!(format_sql(SqlDialect::PostgreSql, raw), expected);
}

#[test]
fn formats_plpgsql_function_preserving_dollar_quoted_body_verbatim() {
    let body = "\
$body$
DECLARE
    v_count int := 0;
BEGIN
    -- comment; inside dollar quote
    IF NEW.status = 'paid;confirmed' THEN
        INSERT INTO audit_log(msg) VALUES ($$nested; dollar; literal$$);
    END IF;
    RETURN NEW;
END;
$body$";
    let raw = format!(
        "create or replace function public.audit_orders(p_limit int default 10) returns trigger language plpgsql as {body}; select $1::int, tags[1] from orders where ok = true;"
    );

    let formatted = format_sql(SqlDialect::PostgreSql, &raw);
    assert!(formatted.starts_with("CREATE OR REPLACE FUNCTION public.audit_orders(p_limit INT DEFAULT 10) RETURNS TRIGGER LANGUAGE plpgsql AS "));
    assert!(formatted.contains(body));
    assert!(
        formatted.ends_with("\n\nSELECT\n    $1::INT,\n    tags[1]\nFROM orders\nWHERE ok = TRUE;")
    );
}

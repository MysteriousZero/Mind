use super::*;

use super::{analyze_sql, build_sqlite_diagnostic};

#[test]
fn detects_unclosed_literals_comments_and_parens() {
    let str_report = analyze_sql(SqlDialect::Sqlite, "SELECT 'unterminated;");
    assert_eq!(str_report.diagnostics.len(), 1);
    assert!(str_report.diagnostics[0].message.contains("string literal"));
    assert_eq!(str_report.diagnostics[0].line, 1);

    let paren_report = analyze_sql(SqlDialect::Sqlite, "SELECT 1;\nSELECT (1 + 2;");
    assert_eq!(paren_report.diagnostics.len(), 1);
    assert!(paren_report.diagnostics[0].message.contains("parenthesis"));
    assert_eq!(paren_report.diagnostics[0].line, 2);

    let comment_report = analyze_sql(SqlDialect::Sqlite, "/* unclosed comment\nSELECT 1;");
    assert_eq!(comment_report.diagnostics.len(), 1);
    assert!(
        comment_report.diagnostics[0]
            .message
            .contains("block comment")
    );
}

#[test]
fn detects_trailing_commas_and_empty_lists() {
    let comma_report = analyze_sql(SqlDialect::Sqlite, "SELECT id, name, FROM users;");
    assert_eq!(comma_report.diagnostics.len(), 1);
    assert!(
        comma_report.diagnostics[0]
            .message
            .contains("Trailing comma before `FROM`")
    );
    assert!(comma_report.valid_statements.is_empty());

    let empty_in = analyze_sql(SqlDialect::Sqlite, "SELECT * FROM users WHERE id IN ();");
    assert_eq!(empty_in.diagnostics.len(), 1);
    assert!(empty_in.diagnostics[0].message.contains("Empty `IN ()`"));
}

#[test]
fn collects_valid_statements_and_pending_created_tables() {
    let sql =
        "CREATE TABLE IF NOT EXISTS widgets (id INTEGER PRIMARY KEY);\nSELECT * FROM widgets;";
    let report = analyze_sql(SqlDialect::Sqlite, sql);
    assert!(report.diagnostics.is_empty());
    assert_eq!(report.valid_statements.len(), 2);
    assert!(report.pending_objects.contains("widgets"));
}

#[test]
fn handles_postgres_dollar_quotes_nested_comments_escapes_and_arrays() {
    let valid_pg = "\
/* outer /* inner unclosed? */ closed */
CREATE FUNCTION f() RETURNS trigger AS $body$
BEGIN
    -- unclosed ( inside dollar quote and 'quote
    INSERT INTO t VALUES (E'a\\'b', $1::int);
    RETURN NEW;
END;
$body$ LANGUAGE plpgsql;
SELECT tags[1], tags::text[] FROM items WHERE name = E'it\\'s ok';";
    let ok = analyze_sql(SqlDialect::PostgreSql, valid_pg);
    assert!(ok.diagnostics.is_empty(), "{:?}", ok.diagnostics);
    assert_eq!(ok.valid_statements.len(), 2);

    let unclosed_dollar = analyze_sql(SqlDialect::PostgreSql, "SELECT $tag$unclosed;");
    assert_eq!(unclosed_dollar.diagnostics.len(), 1);
    assert!(
        unclosed_dollar.diagnostics[0]
            .message
            .contains("dollar-quoted")
    );

    let unclosed_nested = analyze_sql(
        SqlDialect::PostgreSql,
        "/* outer /* inner */ still open\nSELECT 1;",
    );
    assert_eq!(unclosed_nested.diagnostics.len(), 1);
    assert!(
        unclosed_nested.diagnostics[0]
            .message
            .contains("block comment")
    );

    let unclosed_bracket = analyze_sql(SqlDialect::PostgreSql, "SELECT tags[1 FROM items;");
    assert_eq!(unclosed_bracket.diagnostics.len(), 1);
    assert!(unclosed_bracket.diagnostics[0].message.contains("bracket"));
}

#[test]
fn expands_sqlite_error_offset_to_full_token() {
    let sql = "SELECT * FORM users;";
    let diag = build_sqlite_diagnostic(sql, 0, 9, "near \"FORM\": syntax error");
    assert_eq!(&sql[diag.start_byte..diag.end_byte], "FORM");
    assert_eq!(diag.line, 1);
    assert_eq!(diag.column, 10);
}

use super::{
    SqlDialect, SqlToken, active_statement_at_cursor, split_statements, statement_at_offset,
    strip_identifier_quotes, tokenize_sql,
};

#[test]
fn splits_statements_ignoring_semicolons_in_quotes_and_comments() {
    let sql = "
            -- comment with ;
            INSERT INTO notes VALUES ('a;b');
            /* block ; comment */
            SELECT * FROM notes;
        ";
    assert_eq!(
        split_statements(SqlDialect::Sqlite, sql),
        vec![
            "-- comment with ;\n            INSERT INTO notes VALUES ('a;b')",
            "/* block ; comment */\n            SELECT * FROM notes",
        ]
    );
}

#[test]
fn finds_statement_anywhere_on_the_same_line() {
    let sql = "  SELECT 1;   \nSELECT 'a;b';\n\nSELECT 3;\n";

    assert_eq!(
        statement_at_offset(SqlDialect::Sqlite, sql, 0),
        Some("SELECT 1")
    );
    assert_eq!(
        statement_at_offset(SqlDialect::Sqlite, sql, 6),
        Some("SELECT 1")
    );
    assert_eq!(
        statement_at_offset(SqlDialect::Sqlite, sql, 11),
        Some("SELECT 1")
    );
    assert_eq!(
        statement_at_offset(SqlDialect::Sqlite, sql, 14),
        Some("SELECT 1")
    );

    let line2_start = sql.find("SELECT 'a;b'").unwrap();
    assert_eq!(
        statement_at_offset(SqlDialect::Sqlite, sql, line2_start + 10),
        Some("SELECT 'a;b'")
    );

    let blank_line = sql.find("\n\n").unwrap() + 1;
    assert_eq!(
        statement_at_offset(SqlDialect::Sqlite, sql, blank_line),
        None
    );
}

#[test]
fn keeps_create_trigger_begin_end_as_single_statement() {
    let sql = "\
CREATE TRIGGER trg_loan_insert
AFTER INSERT ON loans
BEGIN
    INSERT INTO loan_audit (loan_id, action, new_status)
    VALUES (NEW.id, 'INSERT', NEW.status);
    UPDATE counters SET n = CASE WHEN NEW.status = 'open' THEN n + 1 ELSE n END;
END;
SELECT 1;";

    let stmts = split_statements(SqlDialect::Sqlite, sql);
    assert_eq!(stmts.len(), 2);
    assert!(stmts[0].starts_with("CREATE TRIGGER trg_loan_insert"));
    assert!(stmts[0].ends_with("END"));
    assert_eq!(stmts[1], "SELECT 1");

    let end_pos = sql.find("END;").unwrap();
    assert_eq!(
        statement_at_offset(SqlDialect::Sqlite, sql, end_pos),
        Some(stmts[0])
    );

    let tx_sql = "BEGIN; SELECT 1; COMMIT;";
    assert_eq!(
        split_statements(SqlDialect::Sqlite, tx_sql),
        vec!["BEGIN", "SELECT 1", "COMMIT"]
    );
}

#[test]
fn postgres_dollar_quoting_preserves_semicolons_and_mismatched_tags() {
    let sql = "\
CREATE FUNCTION audit_fn() RETURNS trigger AS $body$
BEGIN
    INSERT INTO logs(msg) VALUES ('a;b $$not-end$$');
    RETURN NEW;
END;
$body$ LANGUAGE plpgsql;
DO $$ BEGIN PERFORM 1; PERFORM 2; END; $$;
SELECT $1::int;";

    let stmts = split_statements(SqlDialect::PostgreSql, sql);
    assert_eq!(stmts.len(), 3);
    assert!(stmts[0].contains("$body$ LANGUAGE plpgsql"));
    assert!(stmts[1].starts_with("DO $$"));
    assert_eq!(stmts[2], "SELECT $1::int");

    let inside_body = sql.find("PERFORM 1").unwrap();
    assert_eq!(
        statement_at_offset(SqlDialect::PostgreSql, sql, inside_body),
        Some(stmts[1])
    );
    let (_, _, blocked) = active_statement_at_cursor(SqlDialect::PostgreSql, sql, inside_body);
    assert!(blocked);
}

#[test]
fn postgres_tokenizes_type_casts_nested_comments_escapes_and_arrays() {
    let sql = "\
/* outer /* inner ; */ still comment */
SELECT u.id::uuid, E'it\\'s;ok', arr[1] FROM public.\"User\" u;";

    let stmts = split_statements(SqlDialect::PostgreSql, sql);
    assert_eq!(stmts.len(), 1);

    let tokens = tokenize_sql(SqlDialect::PostgreSql, "SELECT u.id::uuid, arr[1]");
    assert!(matches!(tokens.get(4), Some(SqlToken::TypeCast(_))));
    assert!(matches!(
        tokens.get(5),
        Some(SqlToken::Word { text, .. }) if text == "uuid"
    ));
    assert!(matches!(
        tokens.get(7),
        Some(SqlToken::Word { text, .. }) if text == "arr"
    ));
    assert!(matches!(tokens.get(8), Some(SqlToken::Punct(_))));
    assert!(matches!(
        tokens.get(9),
        Some(SqlToken::Word { text, .. }) if text == "1"
    ));
}

#[test]
fn postgres_tracks_begin_atomic_without_breaking_regular_transactions() {
    let sql = "\
BEGIN;
SELECT 1;
COMMIT;
CREATE FUNCTION add_one(x int) RETURNS int
BEGIN ATOMIC
    SELECT x + 1;
END;
SELECT 2;";

    let stmts = split_statements(SqlDialect::PostgreSql, sql);
    assert_eq!(stmts.len(), 5);
    assert_eq!(stmts[0], "BEGIN");
    assert_eq!(stmts[1], "SELECT 1");
    assert_eq!(stmts[2], "COMMIT");
    assert!(stmts[3].starts_with("CREATE FUNCTION add_one"));
    assert!(stmts[3].ends_with("END"));
    assert_eq!(stmts[4], "SELECT 2");
}

#[test]
fn mysql_handles_hash_comments_backticks_escapes_and_routine_bodies() {
    let sql = "\
# hash comment with ;
SELECT `col``name`, 'it\\'s; fine' FROM `users`;
CREATE PROCEDURE bump()
BEGIN
    IF 1 = 1 THEN
        SET @x = 1;
    END IF;
    SELECT @x;
END;
SELECT 2;";
    let stmts = split_statements(SqlDialect::MySql, sql);
    assert_eq!(stmts.len(), 3);
    assert!(stmts[0].contains("`col``name`"));
    assert!(stmts[1].starts_with("CREATE PROCEDURE bump"));
    assert!(stmts[1].ends_with("END"));
    assert_eq!(stmts[2], "SELECT 2");

    assert_eq!(
        strip_identifier_quotes(SqlDialect::MySql, "`col``name`"),
        "col`name"
    );
    assert_eq!(
        strip_identifier_quotes(SqlDialect::MySql, "\"a``b\""),
        "a``b"
    );
}

#[test]
fn mysql_splits_scripts_with_delimiter_directives() {
    let sql = "\
DELIMITER //
CREATE PROCEDURE p()
BEGIN
    SELECT 1;
END//
DELIMITER ;
SELECT 2;";
    let stmts = split_statements(SqlDialect::MySql, sql);
    assert_eq!(stmts.len(), 2);
    assert!(stmts[0].starts_with("CREATE PROCEDURE p()"));
    assert!(stmts[0].ends_with("END"));
    assert_eq!(stmts[1], "SELECT 2");
}

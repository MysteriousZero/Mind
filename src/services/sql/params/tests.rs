use super::extract::extract_statement_parameters;
use super::*;
use crate::services::sql::dialect::SqlDialect;

#[test]
fn extracts_named_numbered_and_anonymous_params_ignoring_literals_and_comments() {
    let sql = "\
            -- ignore :comment and ?\n\
            SELECT * FROM users /* ?2 :block */\n\
            WHERE org = ':quoted' AND \"col?1\" = :org_id\n\
              AND age >= ? AND score > ?5 AND role = :org_id AND tag = @tag AND flag = ?;\
        ";
    let params = extract_statement_parameters(sql);
    assert_eq!(params.len(), 5);

    assert_eq!(params[0].index, 1);
    assert_eq!(params[0].label, ":org_id");

    assert_eq!(params[1].index, 2);
    assert_eq!(params[1].label, "? (#1)");

    assert_eq!(params[2].index, 5);
    assert_eq!(params[2].label, "?5");

    assert_eq!(params[3].index, 6);
    assert_eq!(params[3].label, "@tag");

    assert_eq!(params[4].index, 7);
    assert_eq!(params[4].label, "? (#2)");
}

#[test]
fn extracts_postgres_numbered_dollar_params_and_ignores_casts_and_dollar_quotes() {
    let sql = "SELECT $2::text, $$ignored :a $1$$, $1 FROM t WHERE id = $1;";
    let params = extract_statement_parameters(sql);
    assert_eq!(params.len(), 2);
    assert_eq!(params[0].index, 2);
    assert_eq!(params[0].label, "$2");
    assert_eq!(params[1].index, 1);
    assert_eq!(params[1].label, "$1");
}

#[test]
fn parses_auto_and_explicit_bind_value_modes() {
    assert_eq!(
        parse_bind_value("42", ParamTypeMode::Auto, ":id").unwrap(),
        CellValue::Integer(42)
    );
    assert_eq!(
        parse_bind_value("3.5", ParamTypeMode::Auto, ":price").unwrap(),
        CellValue::Float(3.5)
    );
    assert_eq!(
        parse_bind_value("02138", ParamTypeMode::Auto, ":zip").unwrap(),
        CellValue::Text("02138".into())
    );
    assert_eq!(
        parse_bind_value("42", ParamTypeMode::Text, ":code").unwrap(),
        CellValue::Text("42".into())
    );
    assert_eq!(
        parse_bind_value("ignored", ParamTypeMode::Null, ":opt").unwrap(),
        CellValue::Null
    );
    assert!(parse_bind_value("abc", ParamTypeMode::Integer, ":id").is_err());
}

#[test]
fn builds_dense_vector_with_null_gaps() {
    let dense = dense_param_values(&[
        (1, CellValue::Integer(10)),
        (3, CellValue::Text("x".into())),
    ]);
    assert_eq!(
        dense,
        vec![
            CellValue::Integer(10),
            CellValue::Null,
            CellValue::Text("x".into()),
        ]
    );
}

#[test]
fn mysql_ignores_hash_comments_backslash_escapes_and_user_variables() {
    let sql = "SELECT @user_var, @@version, 'don\\'t ?' FROM t # ignore ?\nWHERE id = ?;";
    let params = extract_statement_parameters_for(SqlDialect::MySql, sql);
    assert_eq!(params.len(), 1);
    assert_eq!(params[0].kind, ParamKind::Anonymous);
    assert_eq!(params[0].index, 1);
}

use super::*;

#[test]
fn parses_postgres_explain_indentation_into_plan_tree() {
    let lines = vec![
        "Sort  (cost=12.40..12.45 rows=20 width=40)".to_string(),
        "  Sort Key: orders.id".to_string(),
        "  ->  Hash Join  (cost=1.10..11.20 rows=20 width=40)".to_string(),
        "        Hash Cond: (orders.customer_id = customers.id)".to_string(),
        "        ->  Seq Scan on orders  (cost=0.00..8.00 rows=20 width=20)".to_string(),
        "        ->  Hash  (cost=1.05..1.05 rows=5 width=24)".to_string(),
        "              ->  Seq Scan on customers  (cost=0.00..1.05 rows=5 width=24)".to_string(),
    ];

    let tree = parse_postgres_explain_lines(&lines);
    assert_eq!(tree.len(), 7);
    assert_eq!(tree[0].parent, 0);
    assert!(tree[0].detail.starts_with("Sort"));
    assert_eq!(tree[2].parent, tree[0].id);
    assert!(tree[2].detail.starts_with("Hash Join"));
    assert_eq!(tree[4].parent, tree[2].id);
    assert!(tree[4].detail.starts_with("Seq Scan on orders"));
    assert_eq!(tree[6].parent, tree[5].id);
}

#[test]
fn builds_postgres_config_with_defaults_and_validates_port() {
    let cfg = ConnectionConfig::new("postgres")
        .with_param("host", "db.example.com")
        .with_param("user", "alice")
        .with_param("database", "app")
        .with_param("sslmode", "verify-full");
    assert!(build_postgres_config(&cfg).is_ok());

    let bad_port = ConnectionConfig::new("postgres")
        .with_param("user", "alice")
        .with_param("port", "abc");
    assert!(build_postgres_config(&bad_port).is_err());

    let bad_ssl = ConnectionConfig::new("postgres")
        .with_param("user", "alice")
        .with_param("sslmode", "bogus");
    assert!(build_postgres_config(&bad_ssl).is_err());
}

#[test]
fn converts_pg_character_positions_and_hints_for_validation() {
    let sql = "SELECT 'héllo', unknown_col FROM users;";
    // 1-based char index of 'unknown_col' (let's compute accurately)
    let char_pos = sql[..sql.find("unknown_col").unwrap()].chars().count() as u32 + 1;
    let offset = error_position_to_byte_offset(sql, Some(&ErrorPosition::Original(char_pos)));
    assert_eq!(offset, sql.find("unknown_col"));

    assert_eq!(
        error_position_to_byte_offset(
            sql,
            Some(&ErrorPosition::Internal {
                position: 1,
                query: "SELECT 1".to_string()
            })
        ),
        None
    );

    assert_eq!(
        format_pg_validation_message(
            "column \"emal\" does not exist",
            Some("Perhaps you meant to reference the column \"users.email\".")
        ),
        "column \"emal\" does not exist (Perhaps you meant to reference the column \"users.email\".)"
    );
}

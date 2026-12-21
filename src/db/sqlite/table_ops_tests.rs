use super::*;
use crate::db::query::RowLocator;

#[test]
fn fetches_paginated_table_rows() {
    let db = Database::open(":memory:").expect("open in-memory db");
    db.execute("CREATE TABLE \"my \"\"items\"\"\" (id INTEGER PRIMARY KEY, label TEXT);")
        .expect("create table");
    for i in 1..=5 {
        db.execute(&format!(
            "INSERT INTO \"my \"\"items\"\"\" (id, label) VALUES ({i}, 'item-{i}');"
        ))
        .expect("insert row");
    }

    let page1 = db
        .fetch_table_rows(&TableQuery {
            table_name: "my \"items\"".to_string(),
            limit: 2,
            offset: 0,
            sort_column: None,
            sort_direction: None,
            filter_where: None,
            search_text: None,
        })
        .expect("fetch page 1");
    assert_eq!(page1.total_rows, 5);
    assert!(page1.editable);
    assert_eq!(page1.result.columns, vec!["id", "label"]);
    assert_eq!(page1.result.rows.len(), 2);
    assert_eq!(page1.result.rows[0][0], CellValue::Integer(1));

    let page3 = db
        .fetch_table_rows(&TableQuery {
            table_name: "my \"items\"".to_string(),
            limit: 2,
            offset: 4,
            sort_column: None,
            sort_direction: None,
            filter_where: None,
            search_text: None,
        })
        .expect("fetch page 3");
    assert_eq!(page3.total_rows, 5);
    assert_eq!(page3.result.rows.len(), 1);
    assert_eq!(page3.result.rows[0][0], CellValue::Integer(5));
}

#[test]
fn sorts_filters_and_searches_table_rows() {
    let db = Database::open(":memory:").expect("open in-memory db");
    db.execute("CREATE TABLE products (id INTEGER PRIMARY KEY, name TEXT, price INTEGER);")
        .expect("create products");
    db.execute(
        "INSERT INTO products (id, name, price) VALUES
         (1, 'Alpha 100%', 30),
         (2, 'Beta', 10),
         (3, 'Gamma 100%', 20);",
    )
    .expect("insert products");

    let searched = db
        .fetch_table_rows(&TableQuery {
            table_name: "products".to_string(),
            limit: 50,
            offset: 0,
            sort_column: Some("price".to_string()),
            sort_direction: Some(SortDirection::Desc),
            filter_where: None,
            search_text: Some("100%".to_string()),
        })
        .expect("search and sort");
    assert_eq!(searched.total_rows, 2);
    assert_eq!(searched.result.rows[0][0], CellValue::Integer(1));
    assert_eq!(searched.result.rows[1][0], CellValue::Integer(3));

    let filtered = db
        .fetch_table_rows(&TableQuery {
            table_name: "products".to_string(),
            limit: 50,
            offset: 0,
            sort_column: Some("price".to_string()),
            sort_direction: Some(SortDirection::Asc),
            filter_where: Some("WHERE price >= 20".to_string()),
            search_text: None,
        })
        .expect("filter and sort");
    assert_eq!(filtered.total_rows, 2);
    assert_eq!(filtered.result.rows[0][0], CellValue::Integer(3));
    assert_eq!(filtered.result.rows[1][0], CellValue::Integer(1));
}

#[test]
fn updates_cells_safely_by_primary_key_and_rowid() {
    let db = Database::open(":memory:").expect("open in-memory db");
    db.execute("CREATE TABLE pk_tbl (a INTEGER, b TEXT, val TEXT, PRIMARY KEY (a, b));")
        .expect("create composite pk table");
    db.execute("INSERT INTO pk_tbl VALUES (1, 'x', 'old'), (1, 'y', 'keep');")
        .expect("insert pk rows");

    let page = db
        .fetch_table_rows(&TableQuery {
            table_name: "pk_tbl".to_string(),
            limit: 50,
            offset: 0,
            sort_column: None,
            sort_direction: None,
            filter_where: None,
            search_text: None,
        })
        .expect("fetch pk table");
    assert!(page.editable);
    let loc = page.row_locators[0].as_ref().expect("pk locator");
    assert!(matches!(loc, RowLocator::PrimaryKey(_)));

    let (updated, _) = db
        .update_table_cell("pk_tbl", loc, "val", &CellValue::Text("new".to_string()))
        .expect("update composite pk row");
    assert_eq!(updated[2], CellValue::Text("new".to_string()));

    db.execute("CREATE TABLE no_pk (name TEXT, qty INTEGER);")
        .expect("create no_pk");
    db.execute("INSERT INTO no_pk VALUES ('dup', 1), ('dup', 2);")
        .expect("insert duplicate values");

    let no_pk_page = db
        .fetch_table_rows(&TableQuery {
            table_name: "no_pk".to_string(),
            limit: 50,
            offset: 0,
            sort_column: None,
            sort_direction: None,
            filter_where: None,
            search_text: None,
        })
        .expect("fetch no_pk");
    assert!(no_pk_page.editable);
    let row2_loc = no_pk_page.row_locators[1].as_ref().expect("rowid locator");
    assert!(matches!(row2_loc, RowLocator::RowId(_)));

    let (updated_row2, _) = db
        .update_table_cell("no_pk", row2_loc, "qty", &CellValue::Integer(99))
        .expect("update second dup row via rowid");
    assert_eq!(updated_row2[1], CellValue::Integer(99));

    let check = db
        .execute("SELECT qty FROM no_pk ORDER BY _rowid_;")
        .expect("verify rows");
    assert_eq!(check.rows[0][0], CellValue::Integer(1));
    assert_eq!(check.rows[1][0], CellValue::Integer(99));

    db.execute("CREATE VIEW v_no_pk AS SELECT name, qty FROM no_pk;")
        .expect("create view");
    let view_page = db
        .fetch_table_rows(&TableQuery {
            table_name: "v_no_pk".to_string(),
            limit: 50,
            offset: 0,
            sort_column: None,
            sort_direction: None,
            filter_where: None,
            search_text: None,
        })
        .expect("fetch view");
    assert!(!view_page.editable);
    assert!(
        db.update_table_cell(
            "v_no_pk",
            &RowLocator::RowId(1),
            "qty",
            &CellValue::Integer(5)
        )
        .is_err()
    );
}

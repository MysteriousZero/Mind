use super::*;
use crate::db::metadata::ColumnMetadata;
use crate::db::query::CellValue;
use crate::db::schema::TableSchema;

#[test]
fn parses_rfc4180_csv_with_quotes_bom_and_embedded_newlines() {
    let csv = "\u{FEFF}id,\"full name\",notes\r\n1,\"Ada, Lovelace\",\"Line 1\nLine \"\"2\"\"\"\r\n2,Bob,\r\n";
    let parsed = parse_csv_str(csv, true, ',').expect("parse csv");
    assert_eq!(parsed.headers, vec!["id", "full_name", "notes"]);
    assert_eq!(parsed.rows.len(), 2);
    assert_eq!(
        parsed.rows[0],
        vec!["1", "Ada, Lovelace", "Line 1\nLine \"2\""]
    );
    assert_eq!(parsed.rows[1], vec!["2", "Bob", ""]);
}

#[test]
fn infers_column_types_and_preserves_leading_zero_strings() {
    let csv = "id,price,zip\n1,12.50,02138\n2,8,00501\n3,,\n";
    let parsed = parse_csv_str(csv, true, ',').expect("parse csv");
    let inferred = infer_column_types(&parsed, true);
    assert_eq!(
        inferred,
        vec![
            InferredColumnType::Integer,
            InferredColumnType::Real,
            InferredColumnType::Text
        ]
    );
}

#[test]
fn detects_semicolon_and_tab_delimiters() {
    assert_eq!(detect_delimiter("a;b;c\n1;2;3\n", None), ';');
    assert_eq!(
        detect_delimiter("a,b\n1,2\n", Some(Path::new("data.tsv"))),
        '\t'
    );
}

#[test]
fn maps_headers_by_name_onto_existing_table_regardless_of_order() {
    let table = TableSchema {
        name: "users".to_string(),
        columns: vec![
            ColumnMetadata {
                name: "id".to_string(),
                data_type: "INTEGER".to_string(),
                not_null: true,
                default_value: None,
                primary_key_position: 1,
            },
            ColumnMetadata {
                name: "name".to_string(),
                data_type: "TEXT".to_string(),
                not_null: true,
                default_value: None,
                primary_key_position: 0,
            },
        ],
        foreign_keys: Vec::new(),
    };

    let parsed = parse_csv_str("name,id\nAlice,42\n", true, ',').expect("parse");
    let mappings = map_csv_to_existing_table(&parsed, &table).expect("map");
    assert_eq!(mappings[0].target_name, "name");
    assert_eq!(mappings[1].target_name, "id");

    let rows = build_typed_rows(&parsed, &mappings, true).expect("typed rows");
    assert_eq!(
        rows,
        vec![vec![
            CellValue::Text("Alice".into()),
            CellValue::Integer(42)
        ]]
    );
}

use super::*;
use mongodb::bson::{Timestamp, doc};

#[test]
fn preserves_all_bson_types_and_validates_typed_edits() {
    let oid = ObjectId::new();
    let dec = Decimal128::from_str("19.99").unwrap();
    let dt = DateTime::parse_rfc3339_str("2026-12-21T08:00:00Z").unwrap();
    let ts = Timestamp {
        time: 100,
        increment: 1,
    };
    let re = Regex {
        pattern: "^foo".into(),
        options: "i".into(),
    };

    let docs = vec![doc! {
        "_id": oid,
        "dec": dec,
        "dt": dt,
        "ts": ts,
        "re": re,
        "min": Bson::MinKey,
        "max": Bson::MaxKey,
        "i32": 7_i32,
    }];
    let res = docs_to_query_result(&docs, None);
    assert!(res.columns.contains(&"dec".to_string()));

    // Type-preserving edits
    assert_eq!(
        cell_to_typed_bson(&CellValue::Text("42".into()), Some(&Bson::Int32(1))).unwrap(),
        Bson::Int32(42)
    );
    assert_eq!(
        cell_to_typed_bson(
            &CellValue::Text("123.45".into()),
            Some(&Bson::Decimal128(dec))
        )
        .unwrap(),
        Bson::Decimal128(Decimal128::from_str("123.45").unwrap())
    );
    assert_eq!(
        cell_to_typed_bson(
            &CellValue::Text(oid.to_hex()),
            Some(&Bson::ObjectId(ObjectId::new()))
        )
        .unwrap(),
        Bson::ObjectId(oid)
    );
    assert!(
        cell_to_typed_bson(
            &CellValue::Text("not-an-oid".into()),
            Some(&Bson::ObjectId(oid))
        )
        .is_err()
    );
    assert!(cell_to_typed_bson(&CellValue::Text("x".into()), Some(&Bson::MinKey)).is_err());
}

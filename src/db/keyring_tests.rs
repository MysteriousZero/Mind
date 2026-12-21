use super::*;

#[test]
fn builds_valid_secret_service_variant_types() {
    let session = ObjectPath::try_from("/org/freedesktop/secrets/session/s1").unwrap();
    let payload = build_create_item_payload(
        &session,
        "postgres://db.example.com:5432/app",
        "alice",
        "Mind: app (alice)",
        "s3cr3t",
    );

    assert_eq!(payload.type_().as_str(), "(a{sv}(oayays)b)");
    assert_eq!(payload.child_value(0).type_().as_str(), "a{sv}");
    assert_eq!(payload.child_value(1).type_().as_str(), "(oayays)");
    assert_eq!(payload.child_value(2).get::<bool>(), Some(true));
}

use gtk::gio;
use gtk::glib;
use gtk::glib::variant::ObjectPath;
use gtk::prelude::ToVariant;
use std::collections::HashMap;

const SECRETS_BUS_NAME: &str = "org.freedesktop.secrets";
const SECRETS_SERVICE_PATH: &str = "/org/freedesktop/secrets";
const DEFAULT_COLLECTION_PATH: &str = "/org/freedesktop/secrets/aliases/default";

const SERVICE_IFACE: &str = "org.freedesktop.Secret.Service";
const COLLECTION_IFACE: &str = "org.freedesktop.Secret.Collection";
const ITEM_IFACE: &str = "org.freedesktop.Secret.Item";
const SESSION_IFACE: &str = "org.freedesktop.Secret.Session";

const DBUS_TIMEOUT_MS: i32 = 2000;
const APP_TAG: &str = "mind";

struct SecretSession {
    conn: gio::DBusConnection,
    path: ObjectPath,
}

impl Drop for SecretSession {
    fn drop(&mut self) {
        let _ = self.conn.call_sync(
            Some(SECRETS_BUS_NAME),
            self.path.as_str(),
            SESSION_IFACE,
            "Close",
            None,
            None,
            gio::DBusCallFlags::NONE,
            500,
            None::<&gio::Cancellable>,
        );
    }
}

fn open_session() -> Result<(gio::DBusConnection, SecretSession), String> {
    let conn = gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>)
        .map_err(|err| format!("D-Bus session bus unavailable: {err}"))?;

    let params = glib::Variant::tuple_from_iter([
        "plain".to_variant(),
        glib::Variant::from_variant(&"".to_variant()),
    ]);
    let reply = conn
        .call_sync(
            Some(SECRETS_BUS_NAME),
            SECRETS_SERVICE_PATH,
            SERVICE_IFACE,
            "OpenSession",
            Some(&params),
            None,
            gio::DBusCallFlags::NONE,
            DBUS_TIMEOUT_MS,
            None::<&gio::Cancellable>,
        )
        .map_err(|err| format!("OS keyring service unavailable: {err}"))?;

    let path = reply
        .child_value(1)
        .get::<ObjectPath>()
        .ok_or_else(|| "Secret Service returned invalid session path.".to_string())?;

    Ok((conn.clone(), SecretSession { conn, path }))
}

pub fn build_attributes(connection_key: &str, user: Option<&str>) -> HashMap<String, String> {
    let mut attrs = HashMap::new();
    attrs.insert("application".to_string(), APP_TAG.to_string());
    attrs.insert("connection_key".to_string(), connection_key.to_string());
    if let Some(u) = user {
        attrs.insert("user".to_string(), u.to_string());
    }
    attrs
}

pub fn build_create_item_payload(
    session_path: &ObjectPath,
    connection_key: &str,
    user: &str,
    label: &str,
    password: &str,
) -> glib::Variant {
    let attrs = build_attributes(connection_key, Some(user));
    let mut props: HashMap<String, glib::Variant> = HashMap::new();
    props.insert(
        "org.freedesktop.Secret.Item.Label".to_string(),
        label.to_variant(),
    );
    props.insert(
        "org.freedesktop.Secret.Item.Attributes".to_string(),
        attrs.to_variant(),
    );

    let secret = glib::Variant::tuple_from_iter([
        session_path.to_variant(),
        Vec::<u8>::new().to_variant(),
        password.as_bytes().to_vec().to_variant(),
        "text/plain".to_variant(),
    ]);

    glib::Variant::tuple_from_iter([props.to_variant(), secret, true.to_variant()])
}

pub fn is_keyring_available() -> bool {
    open_session().is_ok()
}

fn search_matching_items(
    conn: &gio::DBusConnection,
    attrs: &HashMap<String, String>,
) -> Result<(Vec<ObjectPath>, Vec<ObjectPath>), String> {
    let params = glib::Variant::tuple_from_iter([attrs.to_variant()]);
    let reply = conn
        .call_sync(
            Some(SECRETS_BUS_NAME),
            SECRETS_SERVICE_PATH,
            SERVICE_IFACE,
            "SearchItems",
            Some(&params),
            None,
            gio::DBusCallFlags::NONE,
            DBUS_TIMEOUT_MS,
            None::<&gio::Cancellable>,
        )
        .map_err(|err| format!("Failed to search OS keyring: {err}"))?;

    let unlocked = reply
        .child_value(0)
        .get::<Vec<ObjectPath>>()
        .unwrap_or_default();
    let locked = reply
        .child_value(1)
        .get::<Vec<ObjectPath>>()
        .unwrap_or_default();
    Ok((unlocked, locked))
}

fn unlock_items(
    conn: &gio::DBusConnection,
    items: Vec<ObjectPath>,
) -> Result<Vec<ObjectPath>, String> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let params = glib::Variant::tuple_from_iter([items.to_variant()]);
    let reply = conn
        .call_sync(
            Some(SECRETS_BUS_NAME),
            SECRETS_SERVICE_PATH,
            SERVICE_IFACE,
            "Unlock",
            Some(&params),
            None,
            gio::DBusCallFlags::NONE,
            DBUS_TIMEOUT_MS,
            None::<&gio::Cancellable>,
        )
        .map_err(|err| format!("Failed to unlock OS keyring item: {err}"))?;

    Ok(reply
        .child_value(0)
        .get::<Vec<ObjectPath>>()
        .unwrap_or_default())
}

pub fn lookup_password(connection_key: &str, user: &str) -> Result<Option<String>, String> {
    let (conn, session) = open_session()?;
    let attrs = build_attributes(connection_key, Some(user));
    let (mut unlocked, locked) = search_matching_items(&conn, &attrs)?;

    if unlocked.is_empty() && !locked.is_empty() {
        unlocked = unlock_items(&conn, locked)?;
    }
    let Some(first_item) = unlocked.first().cloned() else {
        return Ok(None);
    };

    let get_params = glib::Variant::tuple_from_iter([
        vec![first_item.clone()].to_variant(),
        session.path.to_variant(),
    ]);
    let reply = conn
        .call_sync(
            Some(SECRETS_BUS_NAME),
            SECRETS_SERVICE_PATH,
            SERVICE_IFACE,
            "GetSecrets",
            Some(&get_params),
            None,
            gio::DBusCallFlags::NONE,
            DBUS_TIMEOUT_MS,
            None::<&gio::Cancellable>,
        )
        .map_err(|err| format!("Failed to read password from OS keyring: {err}"))?;

    type SecretTuple = (ObjectPath, Vec<u8>, Vec<u8>, String);
    let secrets = reply
        .child_value(0)
        .get::<HashMap<ObjectPath, SecretTuple>>()
        .ok_or_else(|| "Unexpected secret format from OS keyring.".to_string())?;

    let Some((_, _, secret_bytes, _)) = secrets.get(&first_item) else {
        return Ok(None);
    };
    let password = String::from_utf8(secret_bytes.clone())
        .map_err(|_| "Stored OS keyring password is not valid UTF-8.".to_string())?;
    Ok(Some(password))
}

pub fn store_password(
    connection_key: &str,
    user: &str,
    label: &str,
    password: &str,
) -> Result<(), String> {
    let (conn, session) = open_session()?;
    let payload = build_create_item_payload(&session.path, connection_key, user, label, password);
    let reply = conn
        .call_sync(
            Some(SECRETS_BUS_NAME),
            DEFAULT_COLLECTION_PATH,
            COLLECTION_IFACE,
            "CreateItem",
            Some(&payload),
            None,
            gio::DBusCallFlags::NONE,
            DBUS_TIMEOUT_MS,
            None::<&gio::Cancellable>,
        )
        .map_err(|err| format!("Failed to save password in OS keyring: {err}"))?;

    let prompt_path = reply
        .child_value(1)
        .get::<ObjectPath>()
        .map(|p| p.as_str().to_string())
        .unwrap_or_else(|| "/".to_string());
    if prompt_path != "/" {
        return Err("OS keyring is locked and requires unlocking before saving.".to_string());
    }
    Ok(())
}

pub fn delete_password(connection_key: &str, user: &str) -> Result<(), String> {
    delete_by_attributes(&build_attributes(connection_key, Some(user)))
}

pub fn delete_passwords_for_connection(connection_key: &str) -> Result<(), String> {
    delete_by_attributes(&build_attributes(connection_key, None))
}

fn delete_by_attributes(attrs: &HashMap<String, String>) -> Result<(), String> {
    let (conn, _session) = open_session()?;
    let (unlocked, locked) = search_matching_items(&conn, attrs)?;
    let mut all_items = unlocked;
    all_items.extend(locked);

    for item in all_items {
        let reply = conn
            .call_sync(
                Some(SECRETS_BUS_NAME),
                item.as_str(),
                ITEM_IFACE,
                "Delete",
                None,
                None,
                gio::DBusCallFlags::NONE,
                DBUS_TIMEOUT_MS,
                None::<&gio::Cancellable>,
            )
            .map_err(|err| format!("Failed to delete password from OS keyring: {err}"))?;

        let prompt_path = reply
            .child_value(0)
            .get::<ObjectPath>()
            .map(|p| p.as_str().to_string())
            .unwrap_or_else(|| "/".to_string());
        if prompt_path != "/" {
            return Err("OS keyring is locked and requires unlocking before deleting.".to_string());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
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
}

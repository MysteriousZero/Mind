use super::connection::Database;
use crate::db::error::DbResult;
use crate::db::metadata::{ColumnMetadata, ForeignKeyMetadata};
use crate::db::schema::{SchemaObject, SchemaObjectType, SchemaSnapshot, TableSchema};

impl Database {
    pub fn get_schema_objects(&self) -> DbResult<Vec<SchemaObject>> {
        let mut statement = self.connection.prepare(
            "
            SELECT name, type, tbl_name, sql
            FROM sqlite_schema
            WHERE type IN ('table', 'view', 'index', 'trigger')
              AND name NOT LIKE 'sqlite_%'
            ORDER BY
                CASE type
                    WHEN 'table' THEN 1
                    WHEN 'view' THEN 2
                    WHEN 'index' THEN 3
                    WHEN 'trigger' THEN 4
                END,
                name
            ",
        )?;

        let objects = statement
            .query_map([], |row| {
                let object_type: String = row.get(1)?;

                let object_type = match object_type.as_str() {
                    "table" => SchemaObjectType::Table,
                    "view" => SchemaObjectType::View,
                    "index" => SchemaObjectType::Index,
                    "trigger" => SchemaObjectType::Trigger,
                    _ => unreachable!(),
                };

                Ok(SchemaObject {
                    name: row.get(0)?,
                    object_type,
                    table_name: row.get(2)?,
                    detail: None,
                    sql: row.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<SchemaObject>>>()?;

        Ok(objects)
    }

    pub fn get_table_columns(&self, table_name: &str) -> DbResult<Vec<ColumnMetadata>> {
        let escaped_name = table_name.replace('"', "\"\"");
        let sql = format!("PRAGMA table_info(\"{escaped_name}\")");

        let mut statement = self.connection.prepare(&sql)?;

        let columns = statement
            .query_map([], |row| {
                Ok(ColumnMetadata {
                    name: row.get(1)?,
                    data_type: row.get(2)?,
                    not_null: row.get::<_, i32>(3)? != 0,
                    default_value: row.get(4)?,
                    primary_key_position: row.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<ColumnMetadata>>>()?;

        Ok(columns)
    }

    pub fn get_foreign_keys(&self, table_name: &str) -> DbResult<Vec<ForeignKeyMetadata>> {
        let escaped_name = table_name.replace('"', "\"\"");
        let sql = format!("PRAGMA foreign_key_list(\"{escaped_name}\")");

        let mut statement = self.connection.prepare(&sql)?;

        let foreign_keys = statement
            .query_map([], |row| {
                Ok(ForeignKeyMetadata {
                    id: row.get(0)?,
                    sequence: row.get(1)?,
                    referenced_table: row.get(2)?,
                    from_column: row.get(3)?,
                    to_column: row.get(4)?,
                    on_update: row.get(5)?,
                    on_delete: row.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<ForeignKeyMetadata>>>()?;

        Ok(foreign_keys)
    }

    pub fn load_schema_snapshot(&self) -> DbResult<SchemaSnapshot> {
        let objects = self.get_schema_objects()?;
        let mut tables = Vec::new();

        for object in objects
            .iter()
            .filter(|object| object.object_type == SchemaObjectType::Table)
        {
            let columns = self.get_table_columns(&object.name)?;
            let foreign_keys = self.get_foreign_keys(&object.name)?;
            tables.push(TableSchema {
                name: object.name.clone(),
                columns,
                foreign_keys,
            });
        }

        Ok(SchemaSnapshot {
            schemas: Vec::new(),
            objects,
            tables,
            types: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_schema_columns_and_foreign_keys() {
        let db = Database::open(":memory:").expect("open in-memory db");
        db.execute("CREATE TABLE users (id INTEGER PRIMARY KEY);")
            .expect("create users");
        db.execute(
            "CREATE TABLE orders (
                id INTEGER PRIMARY KEY,
                user_id INTEGER NOT NULL DEFAULT 0 REFERENCES users(id) ON DELETE CASCADE
            );",
        )
        .expect("create orders");
        db.execute("CREATE VIEW user_orders AS SELECT id, user_id FROM orders;")
            .expect("create view");

        let objects = db.get_schema_objects().expect("get schema objects");
        assert!(
            objects
                .iter()
                .any(|o| o.name == "orders" && o.object_type == SchemaObjectType::Table)
        );
        assert!(objects.iter().any(|o| {
            o.name == "user_orders" && o.object_type == SchemaObjectType::View && o.sql.is_some()
        }));

        let columns = db.get_table_columns("orders").expect("get columns");
        assert_eq!(columns.len(), 2);
        assert_eq!(columns[0].primary_key_position, 1);
        assert!(columns[1].not_null);
        assert_eq!(columns[1].default_value.as_deref(), Some("0"));

        let fks = db.get_foreign_keys("orders").expect("get foreign keys");
        assert_eq!(fks.len(), 1);
        assert_eq!(fks[0].referenced_table, "users");
        assert_eq!(fks[0].from_column, "user_id");
        assert_eq!(fks[0].to_column.as_deref(), Some("id"));
        assert_eq!(fks[0].on_delete, "CASCADE");
    }
}

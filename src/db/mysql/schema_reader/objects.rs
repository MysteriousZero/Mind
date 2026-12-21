use crate::db::error::DbResult;
use crate::db::mysql::connection::{map_mysql_error, row_i32, row_opt_string, row_string};
use crate::db::schema::{SchemaObject, SchemaObjectType, SchemaSnapshot};
use mysql::prelude::Queryable;
use mysql::{Conn, Row};

pub(super) fn load_indexes(
    conn: &mut Conn,
    active_schema: &str,
    snapshot: &mut SchemaSnapshot,
) -> DbResult<()> {
    let idx_rows: Vec<Row> = conn
        .exec(
            "SELECT table_name, index_name, non_unique, index_type,
                    GROUP_CONCAT(column_name ORDER BY seq_in_index SEPARATOR ', ') AS cols
             FROM information_schema.statistics
             WHERE table_schema = ?
             GROUP BY table_name, index_name, non_unique, index_type
             ORDER BY table_name, index_name",
            (active_schema,),
        )
        .map_err(|e| map_mysql_error("load MySQL indexes", e))?;
    for r in &idx_rows {
        let tbl = row_string(r, 0);
        let idx_name = row_string(r, 1);
        let non_unique = row_i32(r, 2);
        let idx_type = row_string(r, 3);
        let cols = row_string(r, 4);
        let uniqueness = if idx_name == "PRIMARY" {
            "PRIMARY"
        } else if non_unique == 0 {
            "UNIQUE"
        } else {
            "INDEX"
        };
        snapshot.objects.push(SchemaObject {
            name: idx_name,
            object_type: SchemaObjectType::Index,
            table_name: Some(super::format_mysql_qualified(
                active_schema,
                active_schema,
                &tbl,
            )),
            detail: Some(format!("{uniqueness} ({idx_type})")),
            sql: Some(format!("({cols})")),
        });
    }
    Ok(())
}

pub(super) fn load_triggers(
    conn: &mut Conn,
    active_schema: &str,
    snapshot: &mut SchemaSnapshot,
) -> DbResult<()> {
    let trg_rows: Vec<Row> = conn
        .exec(
            "SELECT trigger_name, event_object_table, action_timing,
                    event_manipulation, action_statement
             FROM information_schema.triggers
             WHERE trigger_schema = ?
             ORDER BY trigger_name",
            (active_schema,),
        )
        .map_err(|e| map_mysql_error("load MySQL triggers", e))?;
    for r in &trg_rows {
        snapshot.objects.push(SchemaObject {
            name: super::format_mysql_qualified(active_schema, active_schema, &row_string(r, 0)),
            object_type: SchemaObjectType::Trigger,
            table_name: row_opt_string(r, 1)
                .map(|tbl| super::format_mysql_qualified(active_schema, active_schema, &tbl)),
            detail: Some(format!("{} {}", row_string(r, 2), row_string(r, 3))),
            sql: row_opt_string(r, 4),
        });
    }
    Ok(())
}

pub(super) fn load_routines(
    conn: &mut Conn,
    active_schema: &str,
    snapshot: &mut SchemaSnapshot,
) -> DbResult<()> {
    let routine_rows: Vec<Row> = conn
        .exec(
            "SELECT routine_name, routine_type, dtd_identifier, routine_definition
             FROM information_schema.routines
             WHERE routine_schema = ?
             ORDER BY routine_type, routine_name",
            (active_schema,),
        )
        .map_err(|e| map_mysql_error("load MySQL routines", e))?;
    for r in &routine_rows {
        let name = row_string(r, 0);
        let rtype = row_string(r, 1);
        let ret = row_opt_string(r, 2);
        let def = row_opt_string(r, 3);
        let object_type = if rtype.eq_ignore_ascii_case("PROCEDURE") {
            SchemaObjectType::Procedure
        } else {
            SchemaObjectType::Function
        };
        snapshot.objects.push(SchemaObject {
            name: super::format_mysql_qualified(active_schema, active_schema, &name),
            object_type,
            table_name: None,
            detail: ret,
            sql: def,
        });
    }
    Ok(())
}

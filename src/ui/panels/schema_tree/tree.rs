use super::builder::{
    append_object_group, append_table_node, append_view_node, build_enums_group,
    build_other_types_group,
};
use super::{SchemaNodeKind, SchemaTreeNode, build_model};
use crate::db::schema::{CustomTypeKind, SchemaObjectType, SchemaSnapshot};
use crate::ui::components::icon::resource_path;
use gtk::{gio, glib};

pub fn build_database_tree(snapshot: &SchemaSnapshot) -> gtk::TreeListModel {
    let database_node = SchemaTreeNode::with_kind(
        "Database",
        &resource_path("database"),
        SchemaNodeKind::Database,
    );

    if snapshot.schemas.is_empty() {
        let tables_group = SchemaTreeNode::new("Tables", &resource_path("folder"));
        for table in &snapshot.tables {
            append_table_node(snapshot, &tables_group, table, &table.name);
        }

        let views_group = SchemaTreeNode::new("Views", &resource_path("eye"));
        for object in snapshot
            .objects
            .iter()
            .filter(|item| item.object_type == SchemaObjectType::View)
        {
            append_view_node(snapshot, &views_group, object, &object.name);
        }

        database_node.append_child(tables_group);
        database_node.append_child(views_group);
        if snapshot
            .types
            .iter()
            .any(|t| t.kind == CustomTypeKind::Enum)
        {
            database_node.append_child(build_enums_group(snapshot, None));
        }
        if snapshot
            .types
            .iter()
            .any(|t| t.kind != CustomTypeKind::Enum)
        {
            database_node.append_child(build_other_types_group(snapshot, None));
        }
    } else {
        let schemas_group = SchemaTreeNode::new("Schemas", &resource_path("folder"));

        for schema_name in &snapshot.schemas {
            let schema_node = SchemaTreeNode::new(schema_name, &resource_path("folder"));

            let tables_group = SchemaTreeNode::new("Tables", &resource_path("folder"));
            for table in &snapshot.tables {
                let (tbl_schema, raw_name) = SchemaSnapshot::split_qualified_name(&table.name);
                if tbl_schema == schema_name {
                    append_table_node(snapshot, &tables_group, table, raw_name);
                }
            }

            let foreign_tables_group = append_object_group(
                snapshot,
                schema_name,
                "Foreign Tables",
                "table",
                SchemaObjectType::ForeignTable,
                true,
            );
            let views_group = append_object_group(
                snapshot,
                schema_name,
                "Views",
                "eye",
                SchemaObjectType::View,
                true,
            );
            let matviews_group = append_object_group(
                snapshot,
                schema_name,
                "Materialized Views",
                "eye",
                SchemaObjectType::MaterializedView,
                true,
            );
            let functions_group = append_object_group(
                snapshot,
                schema_name,
                "Functions",
                "zap",
                SchemaObjectType::Function,
                false,
            );
            let procedures_group = append_object_group(
                snapshot,
                schema_name,
                "Procedures",
                "play",
                SchemaObjectType::Procedure,
                false,
            );
            let sequences_group = append_object_group(
                snapshot,
                schema_name,
                "Sequences",
                "list",
                SchemaObjectType::Sequence,
                false,
            );
            let enums_group = build_enums_group(snapshot, Some(schema_name));
            let types_group = build_other_types_group(snapshot, Some(schema_name));

            schema_node.append_child(tables_group);
            schema_node.append_child(foreign_tables_group);
            schema_node.append_child(views_group);
            schema_node.append_child(matviews_group);
            schema_node.append_child(functions_group);
            schema_node.append_child(procedures_group);
            schema_node.append_child(sequences_group);
            schema_node.append_child(enums_group);
            schema_node.append_child(types_group);
            schemas_group.append_child(schema_node);
        }

        database_node.append_child(schemas_group);
    }

    let root = gio::ListStore::new::<glib::BoxedAnyObject>();
    root.append(&database_node.into_object());

    build_model(root)
}

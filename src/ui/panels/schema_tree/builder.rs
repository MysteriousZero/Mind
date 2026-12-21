use super::{SchemaNodeKind, SchemaTreeNode};
use crate::db::schema::{
    CustomTypeKind, SchemaObject, SchemaObjectType, SchemaSnapshot, TableSchema,
};
use crate::ui::components::icon::resource_path;

pub(super) fn append_table_node(
    snapshot: &SchemaSnapshot,
    tables_group: &SchemaTreeNode,
    table: &TableSchema,
    display_name: &str,
) {
    let table_node = SchemaTreeNode::with_kind(
        display_name,
        &resource_path("table"),
        SchemaNodeKind::Table(table.name.clone()),
    );

    let columns_group = SchemaTreeNode::new("Columns", &resource_path("columns-3"));

    for column in &table.columns {
        let detail = (!column.data_type.is_empty()).then_some(column.data_type.as_str());

        let icon = if column.primary_key_position > 0 {
            resource_path("key-round")
        } else {
            resource_path("file-text")
        };

        let mut meta = Vec::new();
        if !column.data_type.is_empty() {
            meta.push(column.data_type.clone());
        }
        if column.primary_key_position > 0 {
            meta.push("PK".to_string());
        }
        if column.not_null {
            meta.push("NOT NULL".to_string());
        }
        if let Some(default) = column.default_value.as_deref() {
            meta.push(format!("DEFAULT {default}"));
        }
        let tooltip = (!meta.is_empty()).then(|| format!("{} ({})", column.name, meta.join(" · ")));

        columns_group.append_child(
            SchemaTreeNode::with_detail_and_kind(&column.name, detail, &icon, SchemaNodeKind::Item)
                .with_tooltip(tooltip),
        );
    }

    let triggers_group = SchemaTreeNode::new("Triggers", &resource_path("zap"));

    for trigger in snapshot.objects.iter().filter(|item| {
        item.object_type == SchemaObjectType::Trigger
            && item
                .table_name
                .as_deref()
                .is_some_and(|tbl| tbl.eq_ignore_ascii_case(&table.name))
    }) {
        let (_, trigger_label) = SchemaSnapshot::split_qualified_name(&trigger.name);
        triggers_group.append_child(
            SchemaTreeNode::with_kind(trigger_label, &resource_path("zap"), SchemaNodeKind::Item)
                .with_tooltip(trigger.sql.clone()),
        );
    }

    let indexes_group = SchemaTreeNode::new("Indexes", &resource_path("list"));

    for index in snapshot.objects.iter().filter(|item| {
        item.object_type == SchemaObjectType::Index
            && item
                .table_name
                .as_deref()
                .is_some_and(|tbl| tbl.eq_ignore_ascii_case(&table.name))
    }) {
        let (_, index_label) = SchemaSnapshot::split_qualified_name(&index.name);
        indexes_group.append_child(
            SchemaTreeNode::with_kind(index_label, &resource_path("list"), SchemaNodeKind::Item)
                .with_tooltip(index.sql.clone()),
        );
    }

    table_node.append_child(columns_group);
    table_node.append_child(triggers_group);
    table_node.append_child(indexes_group);

    tables_group.append_child(table_node);
}

pub(super) fn append_view_node(
    snapshot: &SchemaSnapshot,
    views_group: &SchemaTreeNode,
    object: &SchemaObject,
    display_name: &str,
) {
    let view_node = SchemaTreeNode::with_kind(
        display_name,
        &resource_path("eye"),
        SchemaNodeKind::View(object.name.clone()),
    )
    .with_tooltip(object.sql.clone());

    for trigger in snapshot.objects.iter().filter(|item| {
        item.object_type == SchemaObjectType::Trigger
            && item
                .table_name
                .as_deref()
                .is_some_and(|tbl| tbl.eq_ignore_ascii_case(&object.name))
    }) {
        let (_, trigger_label) = SchemaSnapshot::split_qualified_name(&trigger.name);
        view_node.append_child(
            SchemaTreeNode::with_kind(trigger_label, &resource_path("zap"), SchemaNodeKind::Item)
                .with_tooltip(trigger.sql.clone()),
        );
    }

    views_group.append_child(view_node);
}

pub(super) fn append_object_group(
    snapshot: &SchemaSnapshot,
    schema_name: &str,
    label: &str,
    icon_name: &str,
    object_type: SchemaObjectType,
    is_browsable_view: bool,
) -> SchemaTreeNode {
    let group = SchemaTreeNode::new(label, &resource_path(icon_name));
    for object in snapshot
        .objects
        .iter()
        .filter(|item| item.object_type == object_type)
    {
        let (obj_schema, raw_name) = SchemaSnapshot::split_qualified_name(&object.name);
        if obj_schema == schema_name {
            if object_type == SchemaObjectType::View
                || object_type == SchemaObjectType::MaterializedView
            {
                append_view_node(snapshot, &group, object, raw_name);
            } else {
                let kind = if is_browsable_view {
                    SchemaNodeKind::View(object.name.clone())
                } else {
                    SchemaNodeKind::Item
                };
                group.append_child(
                    SchemaTreeNode::with_detail_and_kind(
                        raw_name,
                        object.detail.as_deref(),
                        &resource_path(icon_name),
                        kind,
                    )
                    .with_tooltip(object.sql.clone()),
                );
            }
        }
    }
    group
}

pub(super) fn build_enums_group(
    snapshot: &SchemaSnapshot,
    schema_filter: Option<&str>,
) -> SchemaTreeNode {
    let enums_group = SchemaTreeNode::new("Enums", &resource_path("list-tree"));

    for custom_type in snapshot.types.iter().filter(|ty| {
        ty.kind == CustomTypeKind::Enum
            && schema_filter.is_none_or(|schema| ty.schema_name == schema)
    }) {
        let display_name = if schema_filter.is_some() {
            custom_type.raw_name.as_str()
        } else {
            custom_type.name.as_str()
        };
        let enum_node = SchemaTreeNode::with_detail_and_kind(
            display_name,
            Some("enum"),
            &resource_path("list-tree"),
            SchemaNodeKind::Item,
        )
        .with_tooltip(custom_type.sql.clone());

        for value in &custom_type.enum_values {
            enum_node.append_child(
                SchemaTreeNode::with_kind(value, &resource_path("file-text"), SchemaNodeKind::Item)
                    .with_tooltip(Some(format!("{}: '{}'", custom_type.name, value))),
            );
        }

        enums_group.append_child(enum_node);
    }

    enums_group
}

pub(super) fn build_other_types_group(
    snapshot: &SchemaSnapshot,
    schema_filter: Option<&str>,
) -> SchemaTreeNode {
    let types_group = SchemaTreeNode::new("Types", &resource_path("list-tree"));

    for custom_type in snapshot.types.iter().filter(|ty| {
        ty.kind != CustomTypeKind::Enum
            && schema_filter.is_none_or(|schema| ty.schema_name == schema)
    }) {
        let display_name = if schema_filter.is_some() {
            custom_type.raw_name.as_str()
        } else {
            custom_type.name.as_str()
        };
        let type_node = SchemaTreeNode::with_detail_and_kind(
            display_name,
            custom_type.detail.as_deref(),
            &resource_path("list-tree"),
            SchemaNodeKind::Item,
        )
        .with_tooltip(custom_type.sql.clone());
        types_group.append_child(type_node);
    }

    types_group
}

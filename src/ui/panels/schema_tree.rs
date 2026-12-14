use crate::db::schema::{CustomTypeKind, SchemaObject, SchemaObjectType, SchemaSnapshot, TableSchema};
use crate::ui::components::icon::{self, resource_path};
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::collections::HashSet;

#[derive(Debug, Default)]
pub struct TreeState {
    pub expanded_paths: HashSet<Vec<String>>,
    pub selected_path: Option<Vec<String>>,
}

#[derive(Debug, Clone)]
pub enum SchemaNodeKind {
    Database,
    Group,
    Table(String),
    View(String),
    Item,
}

pub struct SchemaTreeNode {
    pub label: String,
    pub detail: Option<String>,
    pub tooltip: Option<String>,
    pub icon_name: String,
    pub kind: SchemaNodeKind,
    pub children: gio::ListStore,
}

impl SchemaTreeNode {
    pub fn new(label: &str, icon_name: &str) -> Self {
        Self::with_kind(label, icon_name, SchemaNodeKind::Group)
    }

    pub fn with_detail_and_kind(
        label: &str,
        detail: Option<&str>,
        icon_name: &str,
        kind: SchemaNodeKind,
    ) -> Self {
        Self {
            label: label.to_string(),
            detail: detail.map(str::to_string),
            tooltip: None,
            icon_name: icon_name.to_string(),
            kind,
            children: gio::ListStore::new::<glib::BoxedAnyObject>(),
        }
    }

    pub fn with_tooltip(mut self, tooltip: Option<String>) -> Self {
        self.tooltip = tooltip;
        self
    }

    pub fn with_kind(label: &str, icon_name: &str, kind: SchemaNodeKind) -> Self {
        Self::with_detail_and_kind(label, None, icon_name, kind)
    }

    pub fn append_child(&self, child: SchemaTreeNode) {
        let child = glib::BoxedAnyObject::new(child);
        self.children.append(&child);
    }

    pub fn into_object(self) -> glib::BoxedAnyObject {
        glib::BoxedAnyObject::new(self)
    }

    pub fn children(&self) -> gio::ListStore {
        self.children.clone()
    }
}

pub fn build_model(root: gio::ListStore) -> gtk::TreeListModel {
    gtk::TreeListModel::new(root, false, false, |item| {
        let object = item.downcast_ref::<glib::BoxedAnyObject>()?;
        let node = object.borrow::<SchemaTreeNode>();

        if node.children().n_items() == 0 {
            None
        } else {
            Some(node.children().upcast())
        }
    })
}

fn append_table_node(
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
            SchemaTreeNode::with_detail_and_kind(
                &column.name,
                detail,
                &icon,
                SchemaNodeKind::Item,
            )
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
            SchemaTreeNode::with_kind(
                trigger_label,
                &resource_path("zap"),
                SchemaNodeKind::Item,
            )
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
            SchemaTreeNode::with_kind(
                index_label,
                &resource_path("list"),
                SchemaNodeKind::Item,
            )
            .with_tooltip(index.sql.clone()),
        );
    }

    table_node.append_child(columns_group);
    table_node.append_child(triggers_group);
    table_node.append_child(indexes_group);

    tables_group.append_child(table_node);
}

fn append_view_node(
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
            SchemaTreeNode::with_kind(
                trigger_label,
                &resource_path("zap"),
                SchemaNodeKind::Item,
            )
            .with_tooltip(trigger.sql.clone()),
        );
    }

    views_group.append_child(view_node);
}

fn append_object_group(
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
            if object_type == SchemaObjectType::View || object_type == SchemaObjectType::MaterializedView {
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

fn build_enums_group(snapshot: &SchemaSnapshot, schema_filter: Option<&str>) -> SchemaTreeNode {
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
                SchemaTreeNode::with_kind(
                    value,
                    &resource_path("file-text"),
                    SchemaNodeKind::Item,
                )
                .with_tooltip(Some(format!("{}: '{}'", custom_type.name, value))),
            );
        }

        enums_group.append_child(enum_node);
    }

    enums_group
}

fn build_other_types_group(snapshot: &SchemaSnapshot, schema_filter: Option<&str>) -> SchemaTreeNode {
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
        if snapshot.types.iter().any(|t| t.kind == CustomTypeKind::Enum) {
            database_node.append_child(build_enums_group(snapshot, None));
        }
        if snapshot.types.iter().any(|t| t.kind != CustomTypeKind::Enum) {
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

pub fn build_view<A>(
    model: gtk::TreeListModel,
    on_activate: A,
) -> (gtk::ListView, gtk::SingleSelection)
where
    A: Fn(&SchemaTreeNode) + 'static,
{
    let selection = gtk::SingleSelection::new(Some(model));
    selection.set_autoselect(false);
    selection.set_can_unselect(true);

    let factory = gtk::SignalListItemFactory::new();

    // Create the visual structure for each row.
    factory.connect_setup(|_, object| {
        let list_item = object
            .downcast_ref::<gtk::ListItem>()
            .expect("Expected ListItem");

        let expander = gtk::TreeExpander::new();

        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        row.set_margin_top(2);
        row.set_margin_bottom(2);

        let icon = gtk::Image::new();
        let label = gtk::Label::new(None);
        label.set_xalign(0.0);
        label.set_hexpand(true);
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);

        let detail = gtk::Label::new(None);
        detail.add_css_class("dim-label");
        detail.add_css_class("caption");
        detail.set_xalign(1.0);
        detail.set_ellipsize(gtk::pango::EllipsizeMode::End);
        detail.set_max_width_chars(11);
        detail.set_visible(false);

        let erd_button = gtk::Button::new();
        erd_button.set_child(Some(&icon::sized_image("git-fork", 14)));
        erd_button.set_tooltip_text(Some("Schema Diagram (Ctrl+Shift+D)"));
        erd_button.add_css_class("flat");
        erd_button.add_css_class("schema-row-action");
        erd_button.set_action_name(Some("win.show-erd"));
        erd_button.set_visible(false);

        row.append(&icon);
        row.append(&label);
        row.append(&detail);
        row.append(&erd_button);

        expander.set_child(Some(&row));
        list_item.set_child(Some(&expander));
    });

    // Populate each row with its tree node's data.
    factory.connect_bind(|_, object| {
        let list_item = object
            .downcast_ref::<gtk::ListItem>()
            .expect("Expected ListItem");

        let Some(list_row) = list_item
            .item()
            .and_then(|item| item.downcast::<gtk::TreeListRow>().ok())
        else {
            return;
        };

        let Some(object) = list_row
            .item()
            .and_then(|item| item.downcast::<glib::BoxedAnyObject>().ok())
        else {
            return;
        };

        let node = object.borrow::<SchemaTreeNode>();

        let Some(expander) = list_item
            .child()
            .and_then(|child| child.downcast::<gtk::TreeExpander>().ok())
        else {
            return;
        };

        expander.set_list_row(Some(&list_row));

        if let Some(row) = expander.child()
            && let Ok(row) = row.downcast::<gtk::Box>()
        {
            if let Some(icon) = row.first_child().and_downcast::<gtk::Image>() {
                if node.icon_name.starts_with('/') {
                    let svg = icon::from_resource(&node.icon_name);
                    icon.set_paintable(Some(&svg));
                    icon.set_pixel_size(16);
                } else {
                    icon.set_icon_name(Some(&node.icon_name));
                }

                if let Some(label) = icon.next_sibling().and_downcast::<gtk::Label>() {
                    label.set_text(&node.label);

                    if let Some(detail) = label.next_sibling().and_downcast::<gtk::Label>() {
                        if let Some(detail_text) = node.detail.as_deref() {
                            detail.set_text(detail_text);
                            detail.set_visible(true);
                        } else {
                            detail.set_text("");
                            detail.set_visible(false);
                        }
                        row.set_tooltip_text(node.tooltip.as_deref());

                        if let Some(erd_button) = detail.next_sibling().and_downcast::<gtk::Button>()
                        {
                            erd_button.set_visible(matches!(node.kind, SchemaNodeKind::Database));
                        }
                    }
                }
            }
        }
    });

    let list_view = gtk::ListView::new(Some(selection.clone()), Some(factory));
    list_view.add_css_class("schema-tree");

    list_view.connect_activate(move |view, position| {
        let Some(object) = view
            .model()
            .and_then(|model| model.item(position))
            .and_then(|item| item.downcast::<gtk::TreeListRow>().ok())
            .and_then(|list_row| list_row.item())
            .and_then(|item| item.downcast::<glib::BoxedAnyObject>().ok())
        else {
            return;
        };

        let node = object.borrow::<SchemaTreeNode>();
        on_activate(&node);
    });

    (list_view, selection)
}

fn row_path(row: &gtk::TreeListRow) -> Vec<String> {
    let mut path = Vec::new();
    let mut current = Some(row.clone());

    while let Some(tree_row) = current {
        if let Some(object) = tree_row
            .item()
            .and_then(|item| item.downcast::<glib::BoxedAnyObject>().ok())
        {
            path.push(object.borrow::<SchemaTreeNode>().label.clone());
        }
        current = tree_row.parent();
    }

    path.reverse();
    path
}

pub fn capture_state(model: &gtk::TreeListModel, selection: &gtk::SingleSelection) -> TreeState {
    let mut expanded_paths = HashSet::new();

    for index in 0..model.n_items() {
        if let Some(row) = model.row(index)
            && row.is_expanded()
        {
            expanded_paths.insert(row_path(&row));
        }
    }

    let selected_path = selection
        .selected_item()
        .and_then(|item| item.downcast::<gtk::TreeListRow>().ok())
        .map(|row| row_path(&row));

    TreeState {
        expanded_paths,
        selected_path,
    }
}

pub fn restore_state(
    model: &gtk::TreeListModel,
    selection: &gtk::SingleSelection,
    state: &TreeState,
) {
    let mut index = 0;
    while index < model.n_items() {
        if let Some(row) = model.row(index) {
            let path = row_path(&row);
            if state.expanded_paths.contains(&path) {
                row.set_expanded(true);
            }
        }
        index += 1;
    }

    if let Some(selected_path) = &state.selected_path {
        for index in 0..model.n_items() {
            if let Some(row) = model.row(index)
                && &row_path(&row) == selected_path
            {
                selection.set_selected(index);
                break;
            }
        }
    }
}

pub fn select_path(
    model: &gtk::TreeListModel,
    selection: &gtk::SingleSelection,
    list_view: &gtk::ListView,
    target_path: &[String],
) -> bool {
    if target_path.is_empty() {
        return false;
    }

    for depth in 1..=target_path.len() {
        let prefix = &target_path[..depth];
        let mut matched_idx = None;

        for index in 0..model.n_items() {
            if let Some(row) = model.row(index)
                && row_path(&row) == prefix
            {
                if depth < target_path.len() {
                    row.set_expanded(true);
                }
                matched_idx = Some(index);
                break;
            }
        }

        let Some(index) = matched_idx else {
            return false;
        };

        if depth == target_path.len() {
            selection.set_selected(index);
            list_view.scroll_to(index, gtk::ListScrollFlags::NONE, None);
            return true;
        }
    }

    false
}

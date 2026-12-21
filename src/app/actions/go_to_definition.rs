use crate::db::schema::SchemaObjectType;
use crate::services::sql::definition::DefinitionTarget;
use crate::ui::panels::editor::EditorPanel;
use crate::ui::panels::schema_browser::SchemaBrowserPanel;
use gtk::gio;
use gtk::prelude::*;
use gtk::{ApplicationWindow, Label};

pub(super) fn schema_tree_path(
    snapshot: Option<&crate::db::schema::SchemaSnapshot>,
    qualified: &str,
    group: &str,
    tail: &[&str],
) -> Vec<String> {
    let is_schema_grouped = snapshot.is_some_and(|s| !s.schemas.is_empty());
    let (mut path, leaf) = if is_schema_grouped {
        let (schema_name, raw_name) =
            crate::db::schema::SchemaSnapshot::split_qualified_name(qualified);
        (
            vec![
                "Database".to_string(),
                "Schemas".to_string(),
                schema_name.to_string(),
            ],
            raw_name.to_string(),
        )
    } else {
        (vec!["Database".to_string()], qualified.to_string())
    };
    path.push(group.to_string());
    path.push(leaf);
    for segment in tail {
        path.push((*segment).to_string());
    }
    path
}

pub(super) fn install_go_to_definition_action(
    window: &ApplicationWindow,
    editor_panel: &EditorPanel,
    schema_panel: &SchemaBrowserPanel,
    status: &Label,
) {
    // Go to Definition (F12, Ctrl+Click, Query menu).
    {
        let go_to_def_action = gio::SimpleAction::new("go-to-definition", None);
        let editor_for_action = editor_panel.clone();
        go_to_def_action.connect_activate(move |_, _| {
            editor_for_action.trigger_go_to_definition();
        });
        window.add_action(&go_to_def_action);

        let schema_for_def = schema_panel.clone();
        let status_for_def = status.clone();
        editor_panel.set_on_go_to_definition(move |maybe_target| {
            let Some(target) = maybe_target else {
                status_for_def.set_text("No SQL definition found at cursor");
                return;
            };

            let current_snapshot = schema_for_def.current_schema();
            let is_schema_grouped = current_snapshot
                .as_ref()
                .is_some_and(|s| !s.schemas.is_empty());
            let build_path = |qualified: &str, group: &str, tail: &[&str]| {
                schema_tree_path(current_snapshot.as_ref(), qualified, group, tail)
            };

            match target {
                DefinitionTarget::Cte { name, .. } => {
                    status_for_def.set_text(&format!("Jumped to CTE {name}"));
                }
                DefinitionTarget::Table { table_name } => {
                    let path = build_path(&table_name, "Tables", &[]);
                    if schema_for_def.navigate_to_path(&path) {
                        status_for_def.set_text(&format!("Navigated to table {table_name}"));
                    } else {
                        status_for_def
                            .set_text(&format!("Table {table_name} not found in schema browser"));
                    }
                }
                DefinitionTarget::Column {
                    table_name,
                    column_name,
                } => {
                    let col_path = build_path(&table_name, "Tables", &["Columns", &column_name]);
                    let view_path = build_path(&table_name, "Views", &[]);
                    if schema_for_def.navigate_to_path(&col_path) {
                        status_for_def
                            .set_text(&format!("Navigated to {table_name}.{column_name}"));
                    } else if schema_for_def.navigate_to_path(&view_path) {
                        status_for_def.set_text(&format!("Navigated to view {table_name}"));
                    } else {
                        status_for_def.set_text(&format!(
                            "Column {table_name}.{column_name} not found in schema browser"
                        ));
                    }
                }
                DefinitionTarget::Object {
                    object_type,
                    name,
                    table_name,
                } => {
                    let navigated = match object_type {
                        SchemaObjectType::Table => {
                            schema_for_def.navigate_to_path(&build_path(&name, "Tables", &[]))
                        }
                        SchemaObjectType::ForeignTable => schema_for_def
                            .navigate_to_path(&build_path(&name, "Foreign Tables", &[])),
                        SchemaObjectType::View => {
                            schema_for_def.navigate_to_path(&build_path(&name, "Views", &[]))
                        }
                        SchemaObjectType::MaterializedView => schema_for_def
                            .navigate_to_path(&build_path(&name, "Materialized Views", &[])),
                        SchemaObjectType::Function => {
                            schema_for_def.navigate_to_path(&build_path(&name, "Functions", &[]))
                        }
                        SchemaObjectType::Procedure => {
                            schema_for_def.navigate_to_path(&build_path(&name, "Procedures", &[]))
                        }
                        SchemaObjectType::Sequence => {
                            schema_for_def.navigate_to_path(&build_path(&name, "Sequences", &[]))
                        }
                        SchemaObjectType::Index => {
                            let (_, idx_leaf) = if is_schema_grouped {
                                crate::db::schema::SchemaSnapshot::split_qualified_name(&name)
                            } else {
                                ("", name.as_str())
                            };
                            table_name.as_ref().is_some_and(|tbl| {
                                schema_for_def.navigate_to_path(&build_path(
                                    tbl,
                                    "Tables",
                                    &["Indexes", idx_leaf],
                                ))
                            })
                        }
                        SchemaObjectType::Trigger => {
                            let (_, trg_leaf) = if is_schema_grouped {
                                crate::db::schema::SchemaSnapshot::split_qualified_name(&name)
                            } else {
                                ("", name.as_str())
                            };
                            table_name.as_ref().is_some_and(|tbl| {
                                schema_for_def.navigate_to_path(&build_path(
                                    tbl,
                                    "Tables",
                                    &["Triggers", trg_leaf],
                                )) || schema_for_def.navigate_to_path(&build_path(
                                    tbl,
                                    "Views",
                                    &[trg_leaf],
                                ))
                            })
                        }
                        SchemaObjectType::Type => {
                            schema_for_def.navigate_to_path(&build_path(&name, "Enums", &[]))
                                || schema_for_def.navigate_to_path(&build_path(&name, "Types", &[]))
                        }
                    };
                    if navigated {
                        status_for_def.set_text(&format!("Navigated to {name}"));
                    } else {
                        status_for_def.set_text(&format!("{name} not found in schema browser"));
                    }
                }
            }
        });
    }
}

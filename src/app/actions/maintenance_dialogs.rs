use super::maintenance_ops::{TargetMaintenanceKind, execute_maintenance_op, show_error_alert};
use crate::app::state::AppState;
use crate::db::backend::MaintenanceOperation;
use crate::db::schema::SchemaObjectType;
use crate::ui::panels::results::ResultsPanel;
use crate::ui::panels::schema_browser::SchemaBrowserPanel;
use gtk::prelude::*;
use gtk::{
    ApplicationWindow, Box as GtkBox, Button, CheckButton, DropDown, Label, Orientation,
    StringList, Window,
};

pub(super) fn show_target_maintenance_dialog(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    results_panel: &ResultsPanel,
    schema_panel: &SchemaBrowserPanel,
    kind: TargetMaintenanceKind,
) {
    let driver_id = state
        .session
        .borrow()
        .as_ref()
        .map(|s| s.driver_id())
        .unwrap_or("sqlite");
    let is_postgres = driver_id == "postgres";

    let dialog = Window::builder()
        .title(kind.title())
        .transient_for(window)
        .modal(true)
        .resizable(false)
        .default_width(420)
        .build();

    let content = GtkBox::new(Orientation::Vertical, 12);
    content.set_margin_top(16);
    content.set_margin_bottom(16);
    content.set_margin_start(16);
    content.set_margin_end(16);

    let info_label = Label::new(Some(kind.guidance(driver_id)));
    info_label.set_xalign(0.0);
    info_label.set_wrap(true);
    info_label.add_css_class("dim-label");
    content.append(&info_label);

    let mut targets = vec!["Entire Database".to_string()];
    if kind.allows_table_target(driver_id)
        && let Some(snapshot) = schema_panel.current_schema()
    {
        for tbl in snapshot.tables {
            targets.push(tbl.name);
        }
    }

    let target_label = Label::new(Some("Target"));
    target_label.set_xalign(0.0);
    let target_refs: Vec<&str> = targets.iter().map(String::as_str).collect();
    let target_dropdown = DropDown::from_strings(&target_refs);
    target_dropdown.set_selected(0);
    target_dropdown.set_sensitive(targets.len() > 1);

    content.append(&target_label);
    content.append(&target_dropdown);

    let concurrently_check = CheckButton::with_label(
        "CONCURRENTLY (reduce locks; cannot run inside a transaction block)",
    );
    if matches!(kind, TargetMaintenanceKind::Reindex) && is_postgres {
        content.append(&concurrently_check);
    }

    let actions = GtkBox::new(Orientation::Horizontal, 8);
    actions.set_halign(gtk::Align::End);
    let cancel_btn = Button::with_label("Cancel");
    let run_btn = Button::with_label(kind.action_label());
    run_btn.add_css_class("suggested-action");

    actions.append(&cancel_btn);
    actions.append(&run_btn);
    content.append(&actions);
    dialog.set_child(Some(&content));

    let dialog_cancel = dialog.clone();
    cancel_btn.connect_clicked(move |_| {
        dialog_cancel.close();
    });

    let dialog_run = dialog.clone();
    let win = window.clone();
    let state = state.clone();
    let status = status.clone();
    let results = results_panel.clone();
    run_btn.connect_clicked(move |_| {
        let selected_idx = target_dropdown.selected();
        let target = if selected_idx == 0 || selected_idx == gtk::INVALID_LIST_POSITION {
            None
        } else {
            targets.get(selected_idx as usize).cloned()
        };
        let concurrently = concurrently_check.is_active();
        let op = match kind {
            TargetMaintenanceKind::Analyze => MaintenanceOperation::Analyze { target },
            TargetMaintenanceKind::Vacuum => MaintenanceOperation::Vacuum { target },
            TargetMaintenanceKind::VacuumAnalyze => MaintenanceOperation::VacuumAnalyze { target },
            TargetMaintenanceKind::Reindex => MaintenanceOperation::Reindex {
                target,
                concurrently,
            },
        };
        dialog_run.close();
        execute_maintenance_op(&win, &state, &status, &results, kind.title(), op);
    });

    dialog.present();
}

pub(super) fn show_refresh_matview_dialog(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    results_panel: &ResultsPanel,
    schema_panel: &SchemaBrowserPanel,
) {
    let matviews: Vec<String> = schema_panel
        .current_schema()
        .map(|s| {
            s.objects
                .into_iter()
                .filter(|o| o.object_type == SchemaObjectType::MaterializedView)
                .map(|o| o.name)
                .collect()
        })
        .unwrap_or_default();

    if matviews.is_empty() {
        let msg = "No materialized views found in the connected database.";
        status.set_text(msg);
        show_error_alert(window, "Refresh Materialized View", msg);
        return;
    }

    let dialog = Window::builder()
        .title("Refresh Materialized View")
        .transient_for(window)
        .modal(true)
        .resizable(false)
        .default_width(420)
        .build();

    let content = GtkBox::new(Orientation::Vertical, 12);
    content.set_margin_top(16);
    content.set_margin_bottom(16);
    content.set_margin_start(16);
    content.set_margin_end(16);

    let info_label = Label::new(Some(
        "Replaces materialized view contents. Without CONCURRENTLY, readers are blocked while refreshing; CONCURRENTLY requires a unique index and cannot run inside a transaction.",
    ));
    info_label.set_xalign(0.0);
    info_label.set_wrap(true);
    info_label.add_css_class("dim-label");
    content.append(&info_label);

    let view_label = Label::new(Some("Materialized View"));
    view_label.set_xalign(0.0);
    let view_refs: Vec<&str> = matviews.iter().map(String::as_str).collect();
    let view_dropdown = DropDown::new(Some(StringList::new(&view_refs)), gtk::Expression::NONE);
    view_dropdown.set_selected(0);

    let concurrently_check = CheckButton::with_label(
        "CONCURRENTLY (requires a unique index; cannot run inside a transaction block)",
    );

    content.append(&view_label);
    content.append(&view_dropdown);
    content.append(&concurrently_check);

    let actions = GtkBox::new(Orientation::Horizontal, 8);
    actions.set_halign(gtk::Align::End);
    let cancel_btn = Button::with_label("Cancel");
    let run_btn = Button::with_label("Refresh View");
    run_btn.add_css_class("suggested-action");
    actions.append(&cancel_btn);
    actions.append(&run_btn);
    content.append(&actions);
    dialog.set_child(Some(&content));

    let dialog_cancel = dialog.clone();
    cancel_btn.connect_clicked(move |_| {
        dialog_cancel.close();
    });

    let dialog_run = dialog.clone();
    let win = window.clone();
    let state = state.clone();
    let status = status.clone();
    let results = results_panel.clone();
    run_btn.connect_clicked(move |_| {
        let idx = view_dropdown.selected();
        let Some(view_name) = matviews.get(idx as usize).cloned() else {
            return;
        };
        let op = MaintenanceOperation::RefreshMaterializedView {
            view_name,
            concurrently: concurrently_check.is_active(),
        };
        dialog_run.close();
        execute_maintenance_op(
            &win,
            &state,
            &status,
            &results,
            "Refresh Materialized View",
            op,
        );
    });

    dialog.present();
}

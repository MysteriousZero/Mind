use gtk::prelude::*;
use gtk::{Align, Box as GtkBox, Label, Orientation, ScrolledWindow, Separator};

use crate::services::query_service::format_duration_ms;
use crate::services::sql::explain::{ExplainDisplayNode, ExplainPlanAnalysis, PlanStepKind};
use crate::ui::components::icon;

pub fn build_placeholder() -> GtkBox {
    let container = GtkBox::new(Orientation::Vertical, 0);
    container.set_hexpand(true);
    container.set_vexpand(true);

    let label = Label::new(Some(
        "Run Explain Query (Ctrl+Shift+E) to inspect a SQLite execution plan.",
    ));
    label.add_css_class("dim-label");
    label.set_xalign(0.0);
    label.set_margin_start(12);
    label.set_margin_top(12);
    container.append(&label);

    container
}

pub fn build_plan_view(sql: &str, analysis: &ExplainPlanAnalysis, duration_ms: u64) -> GtkBox {
    let container = GtkBox::new(Orientation::Vertical, 0);
    container.set_hexpand(true);
    container.set_vexpand(true);

    // Compact summary header bar.
    let summary_bar = GtkBox::new(Orientation::Horizontal, 8);
    summary_bar.add_css_class("results-subbar");

    let dur = format_duration_ms(duration_ms);
    let steps_label = Label::new(Some(&format!("{} step(s) • {dur}", analysis.total_steps)));
    steps_label.add_css_class("caption");
    summary_bar.append(&steps_label);

    if analysis.index_lookup_count > 0 {
        summary_bar.append(&summary_pill(
            &format!("{} indexed", analysis.index_lookup_count),
            "plan-badge-ok",
        ));
    }
    if analysis.full_scan_count > 0 {
        summary_bar.append(&summary_pill(
            &format!("{} scan(s)", analysis.full_scan_count),
            "plan-badge-warn",
        ));
    }
    if analysis.temp_btree_count > 0 {
        summary_bar.append(&summary_pill(
            &format!("{} temp B-tree", analysis.temp_btree_count),
            "plan-badge-warn",
        ));
    }

    let compact_sql: String = sql.split_whitespace().collect::<Vec<_>>().join(" ");
    let sql_label = Label::new(Some(&compact_sql));
    sql_label.add_css_class("dim-label");
    sql_label.add_css_class("caption");
    sql_label.add_css_class("monospace");
    sql_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    sql_label.set_xalign(1.0);
    sql_label.set_hexpand(true);
    summary_bar.append(&sql_label);

    container.append(&summary_bar);
    container.append(&Separator::new(Orientation::Horizontal));

    let scroll = ScrolledWindow::new();
    scroll.set_hexpand(true);
    scroll.set_vexpand(true);

    if analysis.nodes.is_empty() {
        let empty = Label::new(Some(
            "SQLite produced no execution plan steps for this statement.",
        ));
        empty.add_css_class("dim-label");
        empty.set_xalign(0.0);
        empty.set_margin_start(12);
        empty.set_margin_top(12);
        scroll.set_child(Some(&empty));
    } else {
        let list = GtkBox::new(Orientation::Vertical, 2);
        list.set_margin_top(6);
        list.set_margin_bottom(8);
        for node in &analysis.nodes {
            list.append(&build_plan_row(node));
        }
        scroll.set_child(Some(&list));
    }

    container.append(&scroll);
    container
}

fn summary_pill(text: &str, tone_class: &str) -> Label {
    let label = Label::new(Some(text));
    label.add_css_class("plan-badge");
    label.add_css_class(tone_class);
    label.set_valign(Align::Center);
    label
}

fn build_plan_row(node: &ExplainDisplayNode) -> GtkBox {
    let row = GtkBox::new(Orientation::Horizontal, 8);
    row.add_css_class("plan-row");
    row.set_margin_start(12 + (node.depth.min(8) as i32 * 22));
    row.set_margin_end(12);

    let icon_name = match node.kind {
        PlanStepKind::IndexSearch => "key-round",
        PlanStepKind::Scan => "table",
        PlanStepKind::TempBTree => "zap",
        PlanStepKind::Subquery | PlanStepKind::Compound | PlanStepKind::Info => "list-tree",
    };
    let step_icon = icon::sized_image(icon_name, 14);
    step_icon.add_css_class("dim-label");
    step_icon.set_valign(Align::Center);

    let badge = Label::new(Some(node.kind.badge_label()));
    badge.add_css_class("plan-badge");
    match node.kind {
        PlanStepKind::IndexSearch => badge.add_css_class("plan-badge-ok"),
        PlanStepKind::Scan | PlanStepKind::TempBTree => badge.add_css_class("plan-badge-warn"),
        PlanStepKind::Subquery | PlanStepKind::Compound | PlanStepKind::Info => {
            badge.add_css_class("plan-badge-info");
        }
    }
    badge.set_valign(Align::Center);

    let detail = Label::new(Some(&node.detail));
    detail.add_css_class("monospace");
    detail.set_xalign(0.0);
    detail.set_wrap(true);
    detail.set_selectable(true);
    detail.set_hexpand(true);

    row.append(&step_icon);
    row.append(&badge);
    row.append(&detail);
    row
}

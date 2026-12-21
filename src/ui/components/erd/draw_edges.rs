use super::palette::Palette;
use super::renderer::ErdRenderState;
use crate::services::erd::layout::ErdNodeLayout;
use crate::services::erd::model::{ErdCardinality, ErdEnumUsage, ErdModel, ErdRelationship};
use gtk::cairo::{self, Context};
use std::f64::consts::PI;

pub(super) fn draw_grid(
    cr: &Context,
    w: f64,
    h: f64,
    pan_x: f64,
    pan_y: f64,
    zoom: f64,
    palette: &Palette,
) {
    let spacing = (24.0 * zoom).max(12.0);
    let offset_x = pan_x.rem_euclid(spacing);
    let offset_y = pan_y.rem_euclid(spacing);

    cr.set_source_rgba(palette.dot.0, palette.dot.1, palette.dot.2, palette.dot.3);
    let mut x = offset_x;
    while x < w {
        let mut y = offset_y;
        while y < h {
            cr.rectangle(x - 0.75, y - 0.75, 1.5, 1.5);
            y += spacing;
        }
        x += spacing;
    }
    let _ = cr.fill();
}

pub(super) fn draw_empty_state(cr: &Context, w: f64, h: f64, palette: &Palette) {
    cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
    cr.set_font_size(14.0);
    let msg = "No tables in the connected database";
    if let Ok(ext) = cr.text_extents(msg) {
        cr.set_source_rgb(
            palette.text_muted.0,
            palette.text_muted.1,
            palette.text_muted.2,
        );
        cr.move_to((w - ext.width()) * 0.5, (h + ext.height()) * 0.5);
        let _ = cr.show_text(msg);
    }
}

pub(super) fn draw_enum_usage(
    cr: &Context,
    usage: &ErdEnumUsage,
    state: &ErdRenderState<'_>,
    palette: &Palette,
) {
    let Some(table_node) = state.layout.nodes.get(&usage.table_name) else {
        return;
    };
    let enum_key = ErdModel::enum_node_key(&usage.enum_name);
    let Some(enum_node) = state.layout.nodes.get(&enum_key) else {
        return;
    };

    let col_idx = state
        .model
        .column_row_index(&usage.table_name, &usage.column_name);
    let sy = table_node.column_center_y(col_idx);
    let ey = enum_node.y + enum_node.header_height * 0.5;

    let active_node = state.selected_table.or(state.hovered_table);
    let highlighted = active_node.is_some_and(|n| n == usage.table_name || n == enum_key.as_str());

    if highlighted {
        cr.set_source_rgb(palette.enum_fg.0, palette.enum_fg.1, palette.enum_fg.2);
        cr.set_line_width(1.8);
    } else {
        cr.set_source_rgba(
            palette.enum_edge.0,
            palette.enum_edge.1,
            palette.enum_edge.2,
            palette.enum_edge.3,
        );
        cr.set_line_width(1.2);
    }

    let (sx, dir_s, ex, dir_e) = choose_connection_sides(table_node, enum_node);
    let ctrl = ((ex - sx).abs() * 0.45).clamp(32.0, 120.0);

    cr.set_dash(&[4.0, 4.0], 0.0);
    cr.move_to(sx, sy);
    cr.curve_to(sx + dir_s * ctrl, sy, ex + dir_e * ctrl, ey, ex, ey);
    let _ = cr.stroke();
    cr.set_dash(&[], 0.0);
}

pub(super) fn draw_relationship(
    cr: &Context,
    rel: &ErdRelationship,
    state: &ErdRenderState<'_>,
    palette: &Palette,
) {
    let Some(from_node) = state.layout.nodes.get(&rel.from_table) else {
        return;
    };
    let Some(to_node) = state.layout.nodes.get(&rel.to_table) else {
        return;
    };

    let from_col_idx = rel
        .from_columns
        .first()
        .and_then(|c| state.model.column_row_index(&rel.from_table, c));
    let to_col_idx = rel
        .to_columns
        .first()
        .and_then(|c| state.model.column_row_index(&rel.to_table, c));

    let sy = from_node.column_center_y(from_col_idx);
    let ey = to_node.column_center_y(to_col_idx);

    let active_table = state.selected_table.or(state.hovered_table);
    let highlighted = active_table.is_some_and(|tbl| tbl == rel.from_table || tbl == rel.to_table);

    if highlighted {
        cr.set_source_rgb(palette.accent.0, palette.accent.1, palette.accent.2);
        cr.set_line_width(2.0);
    } else {
        cr.set_source_rgba(
            palette.edge.0,
            palette.edge.1,
            palette.edge.2,
            palette.edge.3,
        );
        cr.set_line_width(1.4);
    }

    if rel.is_self_referential {
        let sx = from_node.x + from_node.width;
        let loop_x = sx + 46.0;
        let ey_loop = if (ey - sy).abs() < 8.0 { sy - 16.0 } else { ey };
        cr.move_to(sx, sy);
        cr.curve_to(loop_x, sy, loop_x, ey_loop, sx, ey_loop);
        let _ = cr.stroke();

        draw_endpoint_marker(
            cr,
            sx,
            sy,
            1.0,
            rel.cardinality == ErdCardinality::ManyToOne,
        );
        draw_endpoint_marker(cr, sx, ey_loop, 1.0, false);
        return;
    }

    let (sx, dir_s, ex, dir_e) = choose_connection_sides(from_node, to_node);
    let ctrl = ((ex - sx).abs() * 0.45).clamp(36.0, 140.0);

    cr.move_to(sx, sy);
    cr.curve_to(sx + dir_s * ctrl, sy, ex + dir_e * ctrl, ey, ex, ey);
    let _ = cr.stroke();

    draw_endpoint_marker(
        cr,
        sx,
        sy,
        dir_s,
        rel.cardinality == ErdCardinality::ManyToOne,
    );
    draw_endpoint_marker(cr, ex, ey, dir_e, false);
}

fn choose_connection_sides(from: &ErdNodeLayout, to: &ErdNodeLayout) -> (f64, f64, f64, f64) {
    if from.x >= to.x + to.width - 12.0 {
        (from.x, -1.0, to.x + to.width, 1.0)
    } else if to.x >= from.x + from.width - 12.0 {
        (from.x + from.width, 1.0, to.x, -1.0)
    } else {
        (from.x + from.width, 1.0, to.x + to.width, 1.0)
    }
}

fn draw_endpoint_marker(cr: &Context, x: f64, y: f64, out_dir: f64, is_many: bool) {
    if is_many {
        cr.move_to(x, y - 5.0);
        cr.line_to(x + out_dir * 8.0, y);
        cr.line_to(x, y + 5.0);
        let _ = cr.stroke();
    } else {
        let tick_x = x + out_dir * 7.0;
        cr.move_to(tick_x, y - 5.0);
        cr.line_to(tick_x, y + 5.0);
        let _ = cr.stroke();
    }
}

pub(super) fn draw_header_pill(
    cr: &Context,
    right_x: f64,
    y: f64,
    label: &str,
    bg: (f64, f64, f64, f64),
    fg: (f64, f64, f64),
) -> f64 {
    cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
    cr.set_font_size(9.0);
    let text_w = cr.text_extents(label).map(|e| e.width()).unwrap_or(28.0);
    let pill_w = text_w + 10.0;
    let x = right_x - pill_w;

    rounded_rect(cr, x, y, pill_w, 16.0, 4.0);
    cr.set_source_rgba(bg.0, bg.1, bg.2, bg.3);
    let _ = cr.fill();

    cr.set_source_rgb(fg.0, fg.1, fg.2);
    cr.move_to(x + 5.0, y + 11.2);
    let _ = cr.show_text(label);
    x
}

pub(super) fn draw_tag(
    cr: &Context,
    x: f64,
    y: f64,
    label: &str,
    bg: (f64, f64, f64, f64),
    fg: (f64, f64, f64),
) {
    rounded_rect(cr, x, y, 20.0, 14.0, 3.0);
    cr.set_source_rgba(bg.0, bg.1, bg.2, bg.3);
    let _ = cr.fill();

    cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
    cr.set_font_size(8.5);
    cr.set_source_rgb(fg.0, fg.1, fg.2);
    cr.move_to(x + 3.0, y + 10.5);
    let _ = cr.show_text(label);
}

pub(super) fn rounded_rect(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w * 0.5).min(h * 0.5);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI * 0.5, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI * 0.5);
    cr.arc(x + r, y + h - r, r, PI * 0.5, PI);
    cr.arc(x + r, y + r, r, PI, PI * 1.5);
    cr.close_path();
}

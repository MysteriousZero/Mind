use crate::services::erd::layout::{ErdGraphLayout, ErdNodeLayout};
use crate::services::erd::model::{
    ErdCardinality, ErdEnum, ErdEnumUsage, ErdModel, ErdRelationship,
};
use crate::ui::theme::colors::{self, ColorPalette};
use gtk::cairo::{self, Context};
use std::f64::consts::PI;
use std::sync::{LazyLock, RwLock};

static ACTIVE_PALETTE: LazyLock<RwLock<Palette>> =
    LazyLock::new(|| RwLock::new(default_palette(false)));

/// Updates the active ERD rendering palette from the dark flag and optional custom colors.
pub fn set_theme(is_dark: bool, custom: Option<&ColorPalette>) {
    let palette = build_palette(is_dark, custom);
    if let Ok(mut guard) = ACTIVE_PALETTE.write() {
        *guard = palette;
    }
}

#[allow(dead_code)]
pub fn set_dark_theme(is_dark: bool) {
    set_theme(is_dark, None);
}

pub struct ErdRenderState<'a> {
    pub model: &'a ErdModel,
    pub layout: &'a ErdGraphLayout,
    pub pan_x: f64,
    pub pan_y: f64,
    pub zoom: f64,
    pub selected_table: Option<&'a str>,
    pub hovered_table: Option<&'a str>,
}

#[derive(Clone, Copy)]
struct Palette {
    bg: (f64, f64, f64),
    dot: (f64, f64, f64, f64),
    card_bg: (f64, f64, f64),
    header_bg: (f64, f64, f64),
    card_border: (f64, f64, f64, f64),
    shadow: (f64, f64, f64, f64),
    accent: (f64, f64, f64),
    text: (f64, f64, f64),
    text_muted: (f64, f64, f64),
    edge: (f64, f64, f64, f64),
    pk_bg: (f64, f64, f64, f64),
    pk_fg: (f64, f64, f64),
    fk_bg: (f64, f64, f64, f64),
    fk_fg: (f64, f64, f64),
    enum_bg: (f64, f64, f64, f64),
    enum_fg: (f64, f64, f64),
    enum_header_bg: (f64, f64, f64),
    enum_edge: (f64, f64, f64, f64),
    row_hover: (f64, f64, f64, f64),
}

fn default_palette(dark: bool) -> Palette {
    if dark {
        Palette {
            bg: (0.11, 0.12, 0.14),
            dot: (1.0, 1.0, 1.0, 0.08),
            card_bg: (0.16, 0.17, 0.20),
            header_bg: (0.20, 0.22, 0.26),
            card_border: (1.0, 1.0, 1.0, 0.14),
            shadow: (0.0, 0.0, 0.0, 0.32),
            accent: (0.38, 0.63, 0.92),
            text: (0.93, 0.94, 0.96),
            text_muted: (0.63, 0.66, 0.72),
            edge: (0.60, 0.64, 0.72, 0.55),
            pk_bg: (0.90, 0.65, 0.10, 0.20),
            pk_fg: (0.97, 0.76, 0.28),
            fk_bg: (0.21, 0.52, 0.89, 0.22),
            fk_fg: (0.47, 0.73, 0.98),
            enum_bg: (0.62, 0.43, 0.95, 0.20),
            enum_fg: (0.78, 0.64, 0.98),
            enum_header_bg: (0.23, 0.20, 0.29),
            enum_edge: (0.68, 0.52, 0.94, 0.45),
            row_hover: (1.0, 1.0, 1.0, 0.04),
        }
    } else {
        Palette {
            bg: (0.97, 0.97, 0.98),
            dot: (0.0, 0.0, 0.0, 0.10),
            card_bg: (1.0, 1.0, 1.0),
            header_bg: (0.94, 0.95, 0.97),
            card_border: (0.0, 0.0, 0.0, 0.15),
            shadow: (0.0, 0.0, 0.0, 0.08),
            accent: (0.21, 0.52, 0.89),
            text: (0.13, 0.14, 0.16),
            text_muted: (0.45, 0.48, 0.54),
            edge: (0.35, 0.39, 0.46, 0.55),
            pk_bg: (0.85, 0.55, 0.0, 0.14),
            pk_fg: (0.68, 0.42, 0.0),
            fk_bg: (0.21, 0.52, 0.89, 0.14),
            fk_fg: (0.11, 0.40, 0.75),
            enum_bg: (0.50, 0.28, 0.85, 0.13),
            enum_fg: (0.42, 0.20, 0.75),
            enum_header_bg: (0.94, 0.92, 0.98),
            enum_edge: (0.50, 0.28, 0.85, 0.40),
            row_hover: (0.0, 0.0, 0.0, 0.03),
        }
    }
}

fn mix_rgb(a: (f64, f64, f64), b: (f64, f64, f64), t: f64) -> (f64, f64, f64) {
    let t = t.clamp(0.0, 1.0);
    (
        a.0 + (b.0 - a.0) * t,
        a.1 + (b.1 - a.1) * t,
        a.2 + (b.2 - a.2) * t,
    )
}

fn parse_opt_rgb(hex: Option<&String>) -> Option<(f64, f64, f64)> {
    hex.and_then(|s| colors::parse_rgb(s))
}

fn build_palette(dark: bool, custom: Option<&ColorPalette>) -> Palette {
    let mut pal = default_palette(dark);
    let Some(custom) = custom else {
        return pal;
    };

    let view_bg = parse_opt_rgb(custom.view_bg.as_ref());
    let window_bg = parse_opt_rgb(custom.window_bg.as_ref());
    let card_bg = parse_opt_rgb(custom.card_bg.as_ref());
    let headerbar_bg = parse_opt_rgb(custom.headerbar_bg.as_ref());
    let fg = parse_opt_rgb(custom.fg.as_ref());
    let accent = parse_opt_rgb(custom.accent.as_ref());
    let warning = parse_opt_rgb(custom.warning.as_ref());

    if let Some(bg) = view_bg.or(window_bg) {
        pal.bg = bg;
    }
    if let Some(c) = card_bg {
        pal.card_bg = c;
    } else if view_bg.is_some() || window_bg.is_some() {
        pal.card_bg = if dark {
            mix_rgb(pal.bg, (1.0, 1.0, 1.0), 0.08)
        } else {
            mix_rgb(pal.bg, (1.0, 1.0, 1.0), 0.25)
        };
    }

    if let Some(fg) = fg {
        pal.text = fg;
    }
    if fg.is_some() || card_bg.is_some() || view_bg.is_some() || window_bg.is_some() {
        pal.text_muted = mix_rgb(pal.text, pal.card_bg, 0.42);
        pal.dot = (
            pal.text.0,
            pal.text.1,
            pal.text.2,
            if dark { 0.08 } else { 0.10 },
        );
        pal.card_border = (pal.text.0, pal.text.1, pal.text.2, 0.16);
        pal.row_hover = (
            pal.text.0,
            pal.text.1,
            pal.text.2,
            if dark { 0.04 } else { 0.03 },
        );
        let edge_rgb = mix_rgb(pal.text, pal.bg, 0.35);
        pal.edge = (edge_rgb.0, edge_rgb.1, edge_rgb.2, 0.60);
    }

    if let Some(hdr) = headerbar_bg {
        pal.header_bg = hdr;
        pal.enum_header_bg = mix_rgb(hdr, pal.enum_fg, 0.14);
    } else if card_bg.is_some() || view_bg.is_some() || window_bg.is_some() {
        pal.header_bg = mix_rgb(pal.card_bg, pal.text, 0.07);
        pal.enum_header_bg = mix_rgb(pal.header_bg, pal.enum_fg, 0.14);
    }

    if let Some(acc) = accent {
        pal.accent = acc;
        pal.fk_fg = acc;
        pal.fk_bg = (acc.0, acc.1, acc.2, if dark { 0.20 } else { 0.14 });
    }
    if let Some(warn) = warning {
        pal.pk_fg = warn;
        pal.pk_bg = (warn.0, warn.1, warn.2, if dark { 0.20 } else { 0.14 });
    }

    pal
}

fn current_palette() -> Palette {
    ACTIVE_PALETTE
        .read()
        .map(|g| *g)
        .unwrap_or_else(|_| default_palette(false))
}

pub fn draw(cr: &Context, width: i32, height: i32, state: &ErdRenderState<'_>) {
    let palette = current_palette();
    let w = width as f64;
    let h = height as f64;

    cr.set_source_rgb(palette.bg.0, palette.bg.1, palette.bg.2);
    cr.rectangle(0.0, 0.0, w, h);
    let _ = cr.fill();

    draw_grid(cr, w, h, state.pan_x, state.pan_y, state.zoom, &palette);

    if state.model.tables.is_empty() && state.model.enums.is_empty() {
        draw_empty_state(cr, w, h, &palette);
        return;
    }

    let _ = cr.save();
    cr.translate(state.pan_x, state.pan_y);
    cr.scale(state.zoom, state.zoom);

    for usage in &state.model.enum_usages {
        draw_enum_usage(cr, usage, state, &palette);
    }

    for rel in &state.model.relationships {
        draw_relationship(cr, rel, state, &palette);
    }

    for node_key in &state.layout.node_order {
        let Some(node) = state.layout.nodes.get(node_key) else {
            continue;
        };
        let is_selected = state.selected_table == Some(node_key.as_str());
        let is_hovered = state.hovered_table == Some(node_key.as_str());

        if let Some(table) = state.model.table(node_key) {
            draw_table_card(cr, node, table, is_selected, is_hovered, &palette);
        } else if let Some(enum_ty) = state.model.enum_by_node_key(node_key) {
            draw_enum_card(cr, node, enum_ty, is_selected, is_hovered, &palette);
        }
    }

    let _ = cr.restore();
}

fn draw_grid(cr: &Context, w: f64, h: f64, pan_x: f64, pan_y: f64, zoom: f64, palette: &Palette) {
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

fn draw_empty_state(cr: &Context, w: f64, h: f64, palette: &Palette) {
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

fn draw_enum_usage(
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

fn draw_relationship(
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

fn draw_table_card(
    cr: &Context,
    node: &ErdNodeLayout,
    table: &crate::services::erd::model::ErdTable,
    is_selected: bool,
    is_hovered: bool,
    palette: &Palette,
) {
    let radius = 8.0;

    // Drop shadow.
    rounded_rect(
        cr,
        node.x + 1.0,
        node.y + 3.0,
        node.width,
        node.height,
        radius,
    );
    cr.set_source_rgba(
        palette.shadow.0,
        palette.shadow.1,
        palette.shadow.2,
        palette.shadow.3,
    );
    let _ = cr.fill();

    // Card background clipped inside rounded rectangle.
    let _ = cr.save();
    rounded_rect(cr, node.x, node.y, node.width, node.height, radius);
    cr.clip();

    cr.set_source_rgb(palette.card_bg.0, palette.card_bg.1, palette.card_bg.2);
    cr.rectangle(node.x, node.y, node.width, node.height);
    let _ = cr.fill();

    // Header band.
    cr.set_source_rgb(
        palette.header_bg.0,
        palette.header_bg.1,
        palette.header_bg.2,
    );
    cr.rectangle(node.x, node.y, node.width, node.header_height);
    let _ = cr.fill();

    // Header separator line.
    cr.set_source_rgba(
        palette.card_border.0,
        palette.card_border.1,
        palette.card_border.2,
        palette.card_border.3,
    );
    cr.set_line_width(1.0);
    cr.move_to(node.x, node.y + node.header_height);
    cr.line_to(node.x + node.width, node.y + node.header_height);
    let _ = cr.stroke();

    // Header title + optional schema pill.
    let mut header_right_edge = node.x + node.width - 10.0;
    if let Some(schema) = table.schema_name.as_deref() {
        header_right_edge = draw_header_pill(
            cr,
            header_right_edge,
            node.y + 8.0,
            schema,
            palette.fk_bg,
            palette.fk_fg,
        );
    }

    cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
    cr.set_font_size(12.0);
    cr.set_source_rgb(palette.text.0, palette.text.1, palette.text.2);
    let display_title = table
        .name
        .split_once('.')
        .map(|(_, raw)| raw)
        .unwrap_or(table.name.as_str());
    let _ = cr.save();
    cr.rectangle(
        node.x + 10.0,
        node.y,
        (header_right_edge - (node.x + 14.0)).max(40.0),
        node.header_height,
    );
    cr.clip();
    cr.move_to(node.x + 10.0, node.y + 20.5);
    let _ = cr.show_text(display_title);
    let _ = cr.restore();

    // Column rows.
    for (idx, col) in table.columns.iter().enumerate() {
        let row_y = node.y + node.header_height + idx as f64 * node.row_height;
        if idx % 2 == 1 {
            cr.set_source_rgba(
                palette.row_hover.0,
                palette.row_hover.1,
                palette.row_hover.2,
                palette.row_hover.3,
            );
            cr.rectangle(node.x, row_y, node.width, node.row_height);
            let _ = cr.fill();
        }

        let mut text_x = node.x + 10.0;
        let baseline_y = row_y + 15.0;

        if col.is_pk {
            draw_tag(cr, text_x, row_y + 4.0, "PK", palette.pk_bg, palette.pk_fg);
            text_x += 24.0;
        }
        if col.is_fk {
            draw_tag(cr, text_x, row_y + 4.0, "FK", palette.fk_bg, palette.fk_fg);
            text_x += 24.0;
        }

        let weight = if col.not_null || col.is_pk {
            cairo::FontWeight::Bold
        } else {
            cairo::FontWeight::Normal
        };
        cr.select_font_face("Sans", cairo::FontSlant::Normal, weight);
        cr.set_font_size(11.0);
        cr.set_source_rgb(palette.text.0, palette.text.1, palette.text.2);

        let type_width = cr
            .text_extents(&col.data_type)
            .map(|e| e.width())
            .unwrap_or(0.0);
        let max_name_w = (node.x + node.width - type_width - 18.0 - text_x).max(32.0);

        let _ = cr.save();
        cr.rectangle(text_x, row_y, max_name_w, node.row_height);
        cr.clip();
        cr.move_to(text_x, baseline_y);
        let _ = cr.show_text(&col.name);
        let _ = cr.restore();

        cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
        cr.set_font_size(10.0);
        cr.set_source_rgb(
            palette.text_muted.0,
            palette.text_muted.1,
            palette.text_muted.2,
        );
        cr.move_to(node.x + node.width - type_width - 10.0, baseline_y);
        let _ = cr.show_text(&col.data_type);
    }

    let _ = cr.restore();

    // Card outline.
    rounded_rect(cr, node.x, node.y, node.width, node.height, radius);
    if is_selected {
        cr.set_source_rgb(palette.accent.0, palette.accent.1, palette.accent.2);
        cr.set_line_width(2.0);
    } else if is_hovered {
        cr.set_source_rgba(palette.accent.0, palette.accent.1, palette.accent.2, 0.65);
        cr.set_line_width(1.5);
    } else {
        cr.set_source_rgba(
            palette.card_border.0,
            palette.card_border.1,
            palette.card_border.2,
            palette.card_border.3,
        );
        cr.set_line_width(1.0);
    }
    let _ = cr.stroke();
}

fn draw_enum_card(
    cr: &Context,
    node: &ErdNodeLayout,
    enum_ty: &ErdEnum,
    is_selected: bool,
    is_hovered: bool,
    palette: &Palette,
) {
    let radius = 8.0;

    rounded_rect(
        cr,
        node.x + 1.0,
        node.y + 3.0,
        node.width,
        node.height,
        radius,
    );
    cr.set_source_rgba(
        palette.shadow.0,
        palette.shadow.1,
        palette.shadow.2,
        palette.shadow.3,
    );
    let _ = cr.fill();

    let _ = cr.save();
    rounded_rect(cr, node.x, node.y, node.width, node.height, radius);
    cr.clip();

    cr.set_source_rgb(palette.card_bg.0, palette.card_bg.1, palette.card_bg.2);
    cr.rectangle(node.x, node.y, node.width, node.height);
    let _ = cr.fill();

    cr.set_source_rgb(
        palette.enum_header_bg.0,
        palette.enum_header_bg.1,
        palette.enum_header_bg.2,
    );
    cr.rectangle(node.x, node.y, node.width, node.header_height);
    let _ = cr.fill();

    cr.set_source_rgba(
        palette.card_border.0,
        palette.card_border.1,
        palette.card_border.2,
        palette.card_border.3,
    );
    cr.set_line_width(1.0);
    cr.move_to(node.x, node.y + node.header_height);
    cr.line_to(node.x + node.width, node.y + node.header_height);
    let _ = cr.stroke();

    let pill_edge = draw_header_pill(
        cr,
        node.x + node.width - 10.0,
        node.y + 8.0,
        &format!("enum · {}", enum_ty.schema_name),
        palette.enum_bg,
        palette.enum_fg,
    );

    let display_name = enum_ty
        .name
        .split_once('.')
        .map(|(_, raw)| raw)
        .unwrap_or(enum_ty.name.as_str());
    cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
    cr.set_font_size(11.5);
    cr.set_source_rgb(palette.text.0, palette.text.1, palette.text.2);
    let _ = cr.save();
    cr.rectangle(
        node.x + 10.0,
        node.y,
        (pill_edge - (node.x + 14.0)).max(36.0),
        node.header_height,
    );
    cr.clip();
    cr.move_to(node.x + 10.0, node.y + 20.5);
    let _ = cr.show_text(display_name);
    let _ = cr.restore();

    for (idx, val) in enum_ty.values.iter().enumerate() {
        let row_y = node.y + node.header_height + idx as f64 * node.row_height;
        if idx % 2 == 1 {
            cr.set_source_rgba(
                palette.row_hover.0,
                palette.row_hover.1,
                palette.row_hover.2,
                palette.row_hover.3,
            );
            cr.rectangle(node.x, row_y, node.width, node.row_height);
            let _ = cr.fill();
        }
        cr.select_font_face("Sans", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
        cr.set_font_size(10.5);
        cr.set_source_rgb(
            palette.text_muted.0,
            palette.text_muted.1,
            palette.text_muted.2,
        );
        cr.move_to(node.x + 12.0, row_y + 15.0);
        let _ = cr.show_text(&format!("'{val}'"));
    }

    let _ = cr.restore();

    rounded_rect(cr, node.x, node.y, node.width, node.height, radius);
    if is_selected {
        cr.set_source_rgb(palette.enum_fg.0, palette.enum_fg.1, palette.enum_fg.2);
        cr.set_line_width(2.0);
    } else if is_hovered {
        cr.set_source_rgba(palette.enum_fg.0, palette.enum_fg.1, palette.enum_fg.2, 0.7);
        cr.set_line_width(1.5);
    } else {
        cr.set_source_rgba(
            palette.enum_edge.0,
            palette.enum_edge.1,
            palette.enum_edge.2,
            palette.enum_edge.3,
        );
        cr.set_line_width(1.1);
    }
    let _ = cr.stroke();
}

fn draw_header_pill(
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

fn draw_tag(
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

fn rounded_rect(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w * 0.5).min(h * 0.5);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI * 0.5, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI * 0.5);
    cr.arc(x + r, y + h - r, r, PI * 0.5, PI);
    cr.arc(x + r, y + r, r, PI, PI * 1.5);
    cr.close_path();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::theme::colors::ColorVar;

    #[test]
    fn builds_palette_from_custom_colors_and_falls_back_cleanly() {
        let light_default = build_palette(false, None);
        let dark_default = build_palette(true, None);
        assert!(light_default.bg.0 > 0.9 && dark_default.bg.0 < 0.2);

        let mut custom = ColorPalette::default();
        custom
            .set(ColorVar::ViewBg, Some("#102030".to_string()))
            .unwrap();
        custom
            .set(ColorVar::CardBg, Some("#182838".to_string()))
            .unwrap();
        custom
            .set(ColorVar::HeaderbarBg, Some("#203040".to_string()))
            .unwrap();
        custom
            .set(ColorVar::Fg, Some("#e0f0ff".to_string()))
            .unwrap();
        custom
            .set(ColorVar::Accent, Some("#ff8800".to_string()))
            .unwrap();

        let themed = build_palette(true, Some(&custom));
        assert!((themed.bg.0 - 16.0 / 255.0).abs() < 1e-6);
        assert!((themed.card_bg.1 - 40.0 / 255.0).abs() < 1e-6);
        assert!((themed.header_bg.2 - 64.0 / 255.0).abs() < 1e-6);
        assert!((themed.text.0 - 224.0 / 255.0).abs() < 1e-6);
        assert!((themed.accent.0 - 1.0).abs() < 1e-6);
        assert_eq!(themed.fk_fg, themed.accent);
    }
}

use super::draw_cards::draw_table_card;
use super::draw_edges::{
    draw_empty_state, draw_enum_usage, draw_grid, draw_header_pill, draw_relationship, rounded_rect,
};
pub use super::palette::set_theme;
use super::palette::{Palette, current_palette};
use crate::services::erd::layout::{ErdGraphLayout, ErdNodeLayout};
use crate::services::erd::model::{ErdEnum, ErdModel};
use gtk::cairo::{self, Context};

pub struct ErdRenderState<'a> {
    pub model: &'a ErdModel,
    pub layout: &'a ErdGraphLayout,
    pub pan_x: f64,
    pub pan_y: f64,
    pub zoom: f64,
    pub selected_table: Option<&'a str>,
    pub hovered_table: Option<&'a str>,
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

use super::draw_edges::{draw_header_pill, draw_tag, rounded_rect};
use super::palette::Palette;
use crate::services::erd::layout::ErdNodeLayout;
use gtk::cairo::{self, Context};

pub(super) fn draw_table_card(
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

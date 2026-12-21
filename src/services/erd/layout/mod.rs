mod algo;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;

pub use algo::compute_layout;

use super::model::{ErdEnum, ErdModel, ErdTable};
use std::collections::{HashMap, HashSet};

pub const CARD_MIN_WIDTH: f64 = 220.0;
pub const CARD_MAX_WIDTH: f64 = 320.0;
pub const CARD_HEADER_HEIGHT: f64 = 32.0;
pub const CARD_ROW_HEIGHT: f64 = 22.0;
pub const CARD_FOOTER_PAD: f64 = 6.0;

pub(super) const MARGIN: f64 = 48.0;
pub(super) const H_GAP: f64 = 120.0;
pub(super) const V_GAP: f64 = 42.0;
pub(super) const GRID_H_GAP: f64 = 48.0;
pub(super) const GRID_V_GAP: f64 = 36.0;

#[derive(Debug, Clone, PartialEq)]
pub struct ErdNodeLayout {
    pub table_name: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub header_height: f64,
    pub row_height: f64,
}

impl ErdNodeLayout {
    pub fn contains(&self, wx: f64, wy: f64) -> bool {
        wx >= self.x && wx <= self.x + self.width && wy >= self.y && wy <= self.y + self.height
    }

    pub fn column_center_y(&self, col_index: Option<usize>) -> f64 {
        match col_index {
            Some(idx) => self.y + self.header_height + (idx as f64 + 0.5) * self.row_height,
            None => self.y + self.header_height * 0.5,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ErdGraphLayout {
    pub nodes: HashMap<String, ErdNodeLayout>,
    pub node_order: Vec<String>,
}

impl ErdGraphLayout {
    pub fn bounds(&self) -> (f64, f64, f64, f64) {
        let mut iter = self.nodes.values();
        let Some(first) = iter.next() else {
            return (0.0, 0.0, 0.0, 0.0);
        };
        let mut min_x = first.x;
        let mut min_y = first.y;
        let mut max_x = first.x + first.width;
        let mut max_y = first.y + first.height;

        for node in iter {
            min_x = min_x.min(node.x);
            min_y = min_y.min(node.y);
            max_x = max_x.max(node.x + node.width);
            max_y = max_y.max(node.y + node.height);
        }
        (min_x, min_y, max_x - min_x, max_y - min_y)
    }
}

pub fn measure_table_size(table: &ErdTable) -> (f64, f64) {
    let schema_chars = table
        .schema_name
        .as_deref()
        .map_or(0, |s| s.chars().count() + 4);
    let title_chars = table.name.chars().count() + schema_chars + 6;
    let max_row_chars = table
        .columns
        .iter()
        .map(|col| {
            let badge_chars = if col.is_pk && col.is_fk {
                7
            } else if col.is_pk || col.is_fk {
                4
            } else {
                0
            };
            badge_chars + col.name.chars().count() + col.data_type.chars().count() + 4
        })
        .max()
        .unwrap_or(14);

    let est_width = (title_chars.max(max_row_chars) as f64) * 7.4 + 34.0;
    let width = est_width.clamp(CARD_MIN_WIDTH, CARD_MAX_WIDTH);
    let rows = table.columns.len().max(1) as f64;
    let height = CARD_HEADER_HEIGHT + rows * CARD_ROW_HEIGHT + CARD_FOOTER_PAD;
    (width, height)
}

pub fn measure_enum_size(enum_ty: &ErdEnum) -> (f64, f64) {
    let title_chars = enum_ty.name.chars().count() + enum_ty.schema_name.chars().count() + 14;
    let max_val_chars = enum_ty
        .values
        .iter()
        .map(|v| v.chars().count() + 4)
        .max()
        .unwrap_or(10);
    let est_width = (title_chars.max(max_val_chars) as f64) * 7.4 + 28.0;
    let width = est_width.clamp(180.0, CARD_MAX_WIDTH);
    let rows = enum_ty.values.len().max(1) as f64;
    let height = CARD_HEADER_HEIGHT + rows * CARD_ROW_HEIGHT + CARD_FOOTER_PAD;
    (width, height)
}

pub fn merge_with_saved_positions(
    model: &ErdModel,
    saved_positions: &HashMap<String, (f64, f64)>,
) -> ErdGraphLayout {
    if saved_positions.is_empty() {
        return compute_layout(model);
    }

    let fresh = compute_layout(model);
    let mut nodes: HashMap<String, ErdNodeLayout> = HashMap::new();
    let mut missing = Vec::new();
    let mut max_bottom = MARGIN;

    for name in &fresh.node_order {
        let Some(fresh_node) = fresh.nodes.get(name) else {
            continue;
        };
        if let Some(&(sx, sy)) = saved_positions.get(name) {
            let mut kept = fresh_node.clone();
            kept.x = sx;
            kept.y = sy;
            max_bottom = max_bottom.max(kept.y + kept.height + V_GAP);
            nodes.insert(name.clone(), kept);
        } else {
            missing.push(fresh_node.clone());
        }
    }

    let mut next_x = MARGIN;
    for mut node in missing {
        node.x = next_x;
        node.y = max_bottom;
        next_x += node.width + GRID_H_GAP;
        nodes.insert(node.table_name.clone(), node);
    }

    ErdGraphLayout {
        nodes,
        node_order: fresh.node_order,
    }
}

pub(super) fn assign_layer<'a>(
    node: &'a str,
    parents: &HashMap<&'a str, Vec<&'a str>>,
    active: &mut HashSet<&'a str>,
    done: &mut HashSet<&'a str>,
    layer_of: &mut HashMap<&'a str, usize>,
) -> usize {
    if done.contains(node) {
        return layer_of.get(node).copied().unwrap_or(0);
    }
    if !active.insert(node) {
        // Cycle encountered: break edge safely.
        return 0;
    }

    let mut max_parent_layer = None;
    if let Some(node_parents) = parents.get(node) {
        for &parent in node_parents {
            if active.contains(parent) {
                continue;
            }
            let p_layer = assign_layer(parent, parents, active, done, layer_of);
            max_parent_layer = Some(
                max_parent_layer
                    .map(|cur: usize| cur.max(p_layer))
                    .unwrap_or(p_layer),
            );
        }
    }

    active.remove(node);
    done.insert(node);

    let my_layer = max_parent_layer.map_or(0, |p| p + 1);
    layer_of.insert(node, my_layer);
    my_layer
}

pub(super) fn barycenter(
    node: &str,
    parents: &HashMap<&str, Vec<&str>>,
    y_centers: &HashMap<&str, f64>,
) -> f64 {
    let Some(ps) = parents.get(node) else {
        return f64::MAX;
    };
    let mut sum = 0.0;
    let mut count = 0usize;
    for &p in ps {
        if let Some(&y) = y_centers.get(p) {
            sum += y;
            count += 1;
        }
    }
    if count == 0 {
        f64::MAX
    } else {
        sum / count as f64
    }
}

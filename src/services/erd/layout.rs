use crate::services::erd::model::{ErdEnum, ErdModel, ErdTable};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const CARD_MIN_WIDTH: f64 = 220.0;
pub const CARD_MAX_WIDTH: f64 = 320.0;
pub const CARD_HEADER_HEIGHT: f64 = 32.0;
pub const CARD_ROW_HEIGHT: f64 = 22.0;
pub const CARD_FOOTER_PAD: f64 = 6.0;

const MARGIN: f64 = 48.0;
const H_GAP: f64 = 120.0;
const V_GAP: f64 = 42.0;
const GRID_H_GAP: f64 = 48.0;
const GRID_V_GAP: f64 = 36.0;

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

pub fn compute_layout(model: &ErdModel) -> ErdGraphLayout {
    if model.tables.is_empty() && model.enums.is_empty() {
        return ErdGraphLayout::default();
    }

    let sizes: HashMap<&str, (f64, f64)> = model
        .tables
        .iter()
        .map(|t| (t.name.as_str(), measure_table_size(t)))
        .collect();

    // Parent (to_table) -> Child (from_table) edges for non-self relationships.
    let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut parents: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut connected_set: HashSet<&str> = HashSet::new();

    for rel in &model.relationships {
        if rel.is_self_referential {
            connected_set.insert(rel.from_table.as_str());
            continue;
        }
        connected_set.insert(rel.from_table.as_str());
        connected_set.insert(rel.to_table.as_str());
        children
            .entry(rel.to_table.as_str())
            .or_default()
            .push(rel.from_table.as_str());
        parents
            .entry(rel.from_table.as_str())
            .or_default()
            .push(rel.to_table.as_str());
    }

    let mut nodes: HashMap<String, ErdNodeLayout> = HashMap::new();
    let mut node_order: Vec<String> = Vec::with_capacity(model.tables.len());

    // Assign longest-path topological layers to connected tables, breaking cycles cleanly.
    let connected_tables: Vec<&str> = model
        .tables
        .iter()
        .filter(|t| connected_set.contains(t.name.as_str()))
        .map(|t| t.name.as_str())
        .collect();

    let mut layer_of: HashMap<&str, usize> = HashMap::new();
    for &name in &connected_tables {
        layer_of.insert(name, 0);
    }

    if !connected_tables.is_empty() {
        let mut active = HashSet::new();
        let mut done = HashSet::new();
        for &name in &connected_tables {
            assign_layer(
                name,
                &parents,
                &mut active,
                &mut done,
                &mut layer_of,
            );
        }
    }

    let mut layers: BTreeMap<usize, Vec<&str>> = BTreeMap::new();
    for &name in &connected_tables {
        layers
            .entry(layer_of.get(name).copied().unwrap_or(0))
            .or_default()
            .push(name);
    }

    // Order nodes inside each layer by average parent Y index to reduce crossings.
    let mut y_centers: HashMap<&str, f64> = HashMap::new();
    let mut layer_heights: HashMap<usize, f64> = HashMap::new();
    let mut max_layer_height = 0.0_f64;

    for (&layer_idx, group) in &mut layers {
        group.sort_by(|a, b| {
            let score_a = barycenter(a, &parents, &y_centers);
            let score_b = barycenter(b, &parents, &y_centers);
            score_a
                .partial_cmp(&score_b)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.cmp(b))
        });

        let total_h: f64 = group
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let h = sizes[name].1;
                if i > 0 { h + V_GAP } else { h }
            })
            .sum();
        layer_heights.insert(layer_idx, total_h);
        max_layer_height = max_layer_height.max(total_h);

        let mut cursor_y = 0.0;
        for name in group.iter() {
            let h = sizes[name].1;
            y_centers.insert(name, cursor_y + h * 0.5);
            cursor_y += h + V_GAP;
        }
    }

    let mut cursor_x = MARGIN;
    let mut connected_bottom = MARGIN;

    for (layer_idx, group) in &layers {
        let layer_w = group
            .iter()
            .map(|name| sizes[name].0)
            .fold(CARD_MIN_WIDTH, f64::max);
        let layer_h = layer_heights.get(layer_idx).copied().unwrap_or(0.0);
        let mut cursor_y = MARGIN + ((max_layer_height - layer_h) * 0.5).max(0.0);

        for &name in group {
            let (width, height) = sizes[name];
            nodes.insert(
                name.to_string(),
                ErdNodeLayout {
                    table_name: name.to_string(),
                    x: cursor_x,
                    y: cursor_y,
                    width,
                    height,
                    header_height: CARD_HEADER_HEIGHT,
                    row_height: CARD_ROW_HEIGHT,
                },
            );
            node_order.push(name.to_string());
            cursor_y += height + V_GAP;
            connected_bottom = connected_bottom.max(cursor_y);
        }

        cursor_x += layer_w + H_GAP;
    }

    // Place standalone tables in a compact grid below any connected components.
    let standalone: Vec<&str> = model
        .tables
        .iter()
        .filter(|t| !connected_set.contains(t.name.as_str()))
        .map(|t| t.name.as_str())
        .collect();

    if !standalone.is_empty() {
        let cols = (standalone.len() as f64).sqrt().ceil().max(1.0) as usize;
        let mut grid_y = if connected_tables.is_empty() {
            MARGIN
        } else {
            connected_bottom + 32.0
        };

        for chunk in standalone.chunks(cols) {
            let mut grid_x = MARGIN;
            let mut row_max_h = 0.0_f64;
            for &name in chunk {
                let (width, height) = sizes[name];
                nodes.insert(
                    name.to_string(),
                    ErdNodeLayout {
                        table_name: name.to_string(),
                        x: grid_x,
                        y: grid_y,
                        width,
                        height,
                        header_height: CARD_HEADER_HEIGHT,
                        row_height: CARD_ROW_HEIGHT,
                    },
                );
                node_order.push(name.to_string());
                grid_x += width + GRID_H_GAP;
                row_max_h = row_max_h.max(height);
            }
            grid_y += row_max_h + GRID_V_GAP;
        }
        connected_bottom = connected_bottom.max(grid_y);
    }

    if !model.enums.is_empty() {
        let mut enum_x = cursor_x.max(MARGIN);
        let mut enum_y = MARGIN;
        let max_col_h = connected_bottom.max(MARGIN + 380.0);

        if connected_tables.is_empty() {
            let cols = (model.enums.len() as f64).sqrt().ceil().max(1.0) as usize;
            let mut row_y = if standalone.is_empty() {
                MARGIN
            } else {
                connected_bottom + 24.0
            };
            for chunk in model.enums.chunks(cols) {
                let mut col_x = MARGIN;
                let mut row_max_h = 0.0_f64;
                for e in chunk {
                    let key = ErdModel::enum_node_key(&e.name);
                    let (width, height) = measure_enum_size(e);
                    nodes.insert(
                        key.clone(),
                        ErdNodeLayout {
                            table_name: key.clone(),
                            x: col_x,
                            y: row_y,
                            width,
                            height,
                            header_height: CARD_HEADER_HEIGHT,
                            row_height: CARD_ROW_HEIGHT,
                        },
                    );
                    node_order.push(key);
                    col_x += width + GRID_H_GAP;
                    row_max_h = row_max_h.max(height);
                }
                row_y += row_max_h + GRID_V_GAP;
            }
        } else {
            let mut col_w = 0.0_f64;
            for e in &model.enums {
                let key = ErdModel::enum_node_key(&e.name);
                let (width, height) = measure_enum_size(e);
                if enum_y > MARGIN && enum_y + height > max_col_h {
                    enum_x += col_w + GRID_H_GAP;
                    enum_y = MARGIN;
                    col_w = 0.0;
                }
                nodes.insert(
                    key.clone(),
                    ErdNodeLayout {
                        table_name: key.clone(),
                        x: enum_x,
                        y: enum_y,
                        width,
                        height,
                        header_height: CARD_HEADER_HEIGHT,
                        row_height: CARD_ROW_HEIGHT,
                    },
                );
                node_order.push(key);
                enum_y += height + GRID_V_GAP;
                col_w = col_w.max(width);
            }
        }
    }

    ErdGraphLayout { nodes, node_order }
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

fn assign_layer<'a>(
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

fn barycenter(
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

#[cfg(test)]
mod tests {
    use super::{compute_layout, merge_with_saved_positions};
    use crate::services::erd::model::{
        ErdCardinality, ErdColumn, ErdModel, ErdRelationship, ErdTable,
    };
    use std::collections::HashMap;

    fn sample_model() -> ErdModel {
        ErdModel {
            schemas: vec![],
            tables: vec![
                ErdTable {
                    name: "users".to_string(),
                    schema_name: None,
                    columns: vec![ErdColumn {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        is_pk: true,
                        is_fk: false,
                        not_null: true,
                        enum_type_name: None,
                    }],
                },
                ErdTable {
                    name: "orders".to_string(),
                    schema_name: None,
                    columns: vec![
                        ErdColumn {
                            name: "id".to_string(),
                            data_type: "INTEGER".to_string(),
                            is_pk: true,
                            is_fk: false,
                            not_null: true,
                            enum_type_name: None,
                        },
                        ErdColumn {
                            name: "user_id".to_string(),
                            data_type: "INTEGER".to_string(),
                            is_pk: false,
                            is_fk: true,
                            not_null: true,
                            enum_type_name: None,
                        },
                    ],
                },
                ErdTable {
                    name: "audit_log".to_string(),
                    schema_name: None,
                    columns: vec![ErdColumn {
                        name: "id".to_string(),
                        data_type: "INTEGER".to_string(),
                        is_pk: true,
                        is_fk: false,
                        not_null: true,
                        enum_type_name: None,
                    }],
                },
            ],
            enums: vec![],
            relationships: vec![ErdRelationship {
                id: 1,
                from_table: "orders".to_string(),
                from_columns: vec!["user_id".to_string()],
                to_table: "users".to_string(),
                to_columns: vec!["id".to_string()],
                on_delete: "CASCADE".to_string(),
                on_update: "NO ACTION".to_string(),
                is_self_referential: false,
                cardinality: ErdCardinality::ManyToOne,
            }],
            enum_usages: vec![],
        }
    }

    #[test]
    fn lays_out_parent_before_child_without_node_overlap() {
        let model = sample_model();
        let layout = compute_layout(&model);

        let users = &layout.nodes["users"];
        let orders = &layout.nodes["orders"];
        assert!(users.x < orders.x);

        let all: Vec<_> = layout.nodes.values().collect();
        for i in 0..all.len() {
            for j in (i + 1)..all.len() {
                let a = all[i];
                let b = all[j];
                let overlaps = a.x < b.x + b.width
                    && a.x + a.width > b.x
                    && a.y < b.y + b.height
                    && a.y + a.height > b.y;
                assert!(!overlaps, "{} overlaps {}", a.table_name, b.table_name);
            }
        }
    }

    #[test]
    fn preserves_dragged_positions_when_merging_schema_updates() {
        let mut model = sample_model();
        let mut saved = HashMap::new();
        saved.insert("users".to_string(), (500.0, 220.0));
        model.tables.push(ErdTable {
            name: "payments".to_string(),
            schema_name: None,
            columns: vec![],
        });

        let merged = merge_with_saved_positions(&model, &saved);
        assert_eq!(merged.nodes["users"].x, 500.0);
        assert_eq!(merged.nodes["users"].y, 220.0);
        assert!(merged.nodes.contains_key("payments"));
    }
}

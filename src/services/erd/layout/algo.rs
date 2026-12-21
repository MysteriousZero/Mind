use super::super::model::ErdModel;
use super::{
    CARD_HEADER_HEIGHT, CARD_MIN_WIDTH, CARD_ROW_HEIGHT, ErdGraphLayout, ErdNodeLayout, GRID_H_GAP,
    GRID_V_GAP, H_GAP, MARGIN, V_GAP, assign_layer, barycenter, measure_enum_size,
    measure_table_size,
};
use std::collections::{BTreeMap, HashMap, HashSet};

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
            assign_layer(name, &parents, &mut active, &mut done, &mut layer_of);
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

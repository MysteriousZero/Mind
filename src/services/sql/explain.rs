use std::collections::{HashMap, HashSet};

use crate::db::query::ExplainPlanRow;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanStepKind {
    Scan,
    IndexSearch,
    TempBTree,
    Subquery,
    Compound,
    Info,
}

impl PlanStepKind {
    pub fn badge_label(self) -> &'static str {
        match self {
            Self::Scan => "SCAN",
            Self::IndexSearch => "INDEX",
            Self::TempBTree => "TEMP B-TREE",
            Self::Subquery => "SUBQUERY",
            Self::Compound => "COMPOUND",
            Self::Info => "STEP",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplainDisplayNode {
    pub id: i64,
    pub parent: i64,
    pub depth: usize,
    pub detail: String,
    pub kind: PlanStepKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplainPlanAnalysis {
    pub nodes: Vec<ExplainDisplayNode>,
    pub total_steps: usize,
    pub full_scan_count: usize,
    pub index_lookup_count: usize,
    pub temp_btree_count: usize,
}

pub fn classify_detail(detail: &str) -> PlanStepKind {
    let upper = detail.trim().to_ascii_uppercase();

    if upper.contains("TEMP B-TREE") || upper.contains("TEMP TABLE") {
        return PlanStepKind::TempBTree;
    }
    if upper.contains("USING INDEX")
        || upper.contains("USING COVERING INDEX")
        || upper.contains("USING AUTOMATIC")
        || upper.contains("USING INTEGER PRIMARY KEY")
        || upper.contains("USING PRIMARY KEY")
        || upper.starts_with("SEARCH ")
    {
        return PlanStepKind::IndexSearch;
    }
    if upper.contains("SUBQUERY") || upper.starts_with("CO-ROUTINE") {
        return PlanStepKind::Subquery;
    }
    if upper.starts_with("COMPOUND")
        || upper.starts_with("UNION")
        || upper.starts_with("MERGE")
        || upper.starts_with("EXCEPT")
        || upper.starts_with("INTERSECT")
    {
        return PlanStepKind::Compound;
    }
    if upper.starts_with("SCAN ") && !upper.contains("CONSTANT ROW") {
        return PlanStepKind::Scan;
    }

    PlanStepKind::Info
}

pub fn analyze_plan(rows: &[ExplainPlanRow]) -> ExplainPlanAnalysis {
    let known_ids: HashSet<i64> = rows.iter().map(|r| r.id).collect();
    let mut children_by_parent: HashMap<i64, Vec<&ExplainPlanRow>> = HashMap::new();
    let mut roots: Vec<&ExplainPlanRow> = Vec::new();

    for row in rows {
        if row.parent == 0 || !known_ids.contains(&row.parent) {
            roots.push(row);
        } else {
            children_by_parent.entry(row.parent).or_default().push(row);
        }
    }

    let mut nodes = Vec::with_capacity(rows.len());
    let mut visited = HashSet::new();

    fn visit<'a>(
        row: &'a ExplainPlanRow,
        depth: usize,
        children_by_parent: &HashMap<i64, Vec<&'a ExplainPlanRow>>,
        visited: &mut HashSet<i64>,
        out: &mut Vec<ExplainDisplayNode>,
    ) {
        if !visited.insert(row.id) {
            return;
        }
        let kind = classify_detail(&row.detail);
        out.push(ExplainDisplayNode {
            id: row.id,
            parent: row.parent,
            depth,
            detail: row.detail.clone(),
            kind,
        });
        if let Some(children) = children_by_parent.get(&row.id) {
            for child in children {
                visit(child, depth + 1, children_by_parent, visited, out);
            }
        }
    }

    for root in roots {
        visit(root, 0, &children_by_parent, &mut visited, &mut nodes);
    }

    let mut full_scan_count = 0usize;
    let mut index_lookup_count = 0usize;
    let mut temp_btree_count = 0usize;

    for node in &nodes {
        match node.kind {
            PlanStepKind::Scan => full_scan_count += 1,
            PlanStepKind::IndexSearch => index_lookup_count += 1,
            PlanStepKind::TempBTree => temp_btree_count += 1,
            PlanStepKind::Subquery | PlanStepKind::Compound | PlanStepKind::Info => {}
        }
    }

    ExplainPlanAnalysis {
        total_steps: nodes.len(),
        nodes,
        full_scan_count,
        index_lookup_count,
        temp_btree_count,
    }
}

#[cfg(test)]
mod tests {
    use super::{PlanStepKind, analyze_plan, classify_detail};
    use crate::db::query::ExplainPlanRow;

    #[test]
    fn classifies_scans_indexes_temp_btrees_and_subqueries() {
        assert_eq!(classify_detail("SCAN users"), PlanStepKind::Scan);
        assert_eq!(
            classify_detail("SCAN users USING COVERING INDEX idx_email"),
            PlanStepKind::IndexSearch
        );
        assert_eq!(
            classify_detail("SEARCH orders USING INDEX idx_user (user_id=?)"),
            PlanStepKind::IndexSearch
        );
        assert_eq!(
            classify_detail("SEARCH u USING INTEGER PRIMARY KEY (rowid=?)"),
            PlanStepKind::IndexSearch
        );
        assert_eq!(
            classify_detail("USE TEMP B-TREE FOR ORDER BY"),
            PlanStepKind::TempBTree
        );
        assert_eq!(
            classify_detail("CO-ROUTINE recent_orders"),
            PlanStepKind::Subquery
        );
        assert_eq!(classify_detail("SCAN CONSTANT ROW"), PlanStepKind::Info);
    }

    #[test]
    fn builds_depth_ordered_plan_tree_with_counts() {
        let rows = vec![
            ExplainPlanRow {
                id: 2,
                parent: 0,
                detail: "CO-ROUTINE recent_orders".to_string(),
            },
            ExplainPlanRow {
                id: 5,
                parent: 2,
                detail: "SCAN orders".to_string(),
            },
            ExplainPlanRow {
                id: 10,
                parent: 0,
                detail: "SEARCH u USING INTEGER PRIMARY KEY (rowid=?)".to_string(),
            },
            ExplainPlanRow {
                id: 14,
                parent: 0,
                detail: "USE TEMP B-TREE FOR ORDER BY".to_string(),
            },
        ];

        let analysis = analyze_plan(&rows);
        assert_eq!(analysis.total_steps, 4);
        assert_eq!(analysis.full_scan_count, 1);
        assert_eq!(analysis.index_lookup_count, 1);
        assert_eq!(analysis.temp_btree_count, 1);
        assert_eq!(analysis.nodes[0].depth, 0);
        assert_eq!(analysis.nodes[1].depth, 1);
        assert_eq!(analysis.nodes[1].detail, "SCAN orders");
        assert_eq!(analysis.nodes[2].depth, 0);
        assert_eq!(analysis.nodes[3].depth, 0);
    }
}

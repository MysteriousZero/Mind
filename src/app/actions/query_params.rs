use gtk::ApplicationWindow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::db::query::CellValue;
use crate::services::sql::dialect::SqlDialect;
use crate::services::sql::params::{
    CachedParamValue, ParamKind, dense_param_values, extract_statement_parameters_for,
};
use crate::ui::dialogs::bind_params_dialog::{ParamPromptItem, prompt_bind_parameters};

pub type ParamCache = Rc<RefCell<HashMap<String, CachedParamValue>>>;

pub fn new_param_cache() -> ParamCache {
    Rc::new(RefCell::new(HashMap::new()))
}

pub fn resolve_single_params(
    window: &ApplicationWindow,
    dialect: SqlDialect,
    sql: &str,
    dialog_title: &str,
    cache: &ParamCache,
    on_ready: impl FnOnce(Vec<CellValue>) + 'static,
) {
    let specs = extract_statement_parameters_for(dialect, sql);
    if specs.is_empty() {
        on_ready(Vec::new());
        return;
    }

    let items: Vec<ParamPromptItem> = specs
        .iter()
        .map(|s| ParamPromptItem {
            cache_key: s.cache_key.clone(),
            label: s.label.clone(),
        })
        .collect();

    let indexed_keys: Vec<(usize, String)> =
        specs.into_iter().map(|s| (s.index, s.cache_key)).collect();

    prompt_bind_parameters(window, dialog_title, &items, cache, move |bound| {
        let pairs: Vec<(usize, CellValue)> = indexed_keys
            .into_iter()
            .map(|(idx, key)| (idx, bound.get(&key).cloned().unwrap_or(CellValue::Null)))
            .collect();
        on_ready(dense_param_values(&pairs));
    });
}

struct BatchPromptPlan {
    items: Vec<ParamPromptItem>,
    per_statement_keys: Vec<Vec<(usize, String)>>,
}

fn collect_batch_prompt_plan(dialect: SqlDialect, stmt_sqls: &[String]) -> BatchPromptPlan {
    let extracted: Vec<_> = stmt_sqls
        .iter()
        .map(|sql| extract_statement_parameters_for(dialect, sql))
        .collect();

    let multi_stmt_with_params = extracted.iter().filter(|specs| !specs.is_empty()).count() > 1;
    let mut items = Vec::new();
    let mut seen_keys = HashSet::new();
    let mut per_statement_keys = Vec::with_capacity(stmt_sqls.len());

    for (stmt_idx, specs) in extracted.into_iter().enumerate() {
        let mut stmt_keys = Vec::with_capacity(specs.len());
        for spec in specs {
            let (key, label) = match spec.kind {
                ParamKind::Anonymous => {
                    let key = if multi_stmt_with_params {
                        format!("stmt{}:{}", stmt_idx + 1, spec.cache_key)
                    } else {
                        spec.cache_key.clone()
                    };
                    let label = if multi_stmt_with_params {
                        format!("Stmt {} · {}", stmt_idx + 1, spec.label)
                    } else {
                        spec.label.clone()
                    };
                    (key, label)
                }
                ParamKind::Numbered(_) | ParamKind::Named(_) => (spec.cache_key, spec.label),
            };

            if seen_keys.insert(key.clone()) {
                items.push(ParamPromptItem {
                    cache_key: key.clone(),
                    label,
                });
            }
            stmt_keys.push((spec.index, key));
        }
        per_statement_keys.push(stmt_keys);
    }

    BatchPromptPlan {
        items,
        per_statement_keys,
    }
}

fn materialize_batch_params(
    stmt_sqls: Vec<String>,
    per_statement_keys: Vec<Vec<(usize, String)>>,
    bound: &HashMap<String, CellValue>,
) -> Vec<(String, Vec<CellValue>)> {
    stmt_sqls
        .into_iter()
        .zip(per_statement_keys)
        .map(|(sql, keys)| {
            let pairs: Vec<(usize, CellValue)> = keys
                .into_iter()
                .map(|(idx, key)| (idx, bound.get(&key).cloned().unwrap_or(CellValue::Null)))
                .collect();
            (sql, dense_param_values(&pairs))
        })
        .collect()
}

pub fn resolve_batch_params(
    window: &ApplicationWindow,
    dialect: SqlDialect,
    stmt_sqls: Vec<String>,
    cache: &ParamCache,
    on_ready: impl FnOnce(Vec<(String, Vec<CellValue>)>) + 'static,
) {
    let plan = collect_batch_prompt_plan(dialect, &stmt_sqls);
    if plan.items.is_empty() {
        on_ready(stmt_sqls.into_iter().map(|sql| (sql, Vec::new())).collect());
        return;
    }

    let per_stmt_keys = plan.per_statement_keys;
    prompt_bind_parameters(
        window,
        "Bind Query Parameters",
        &plan.items,
        cache,
        move |bound| {
            on_ready(materialize_batch_params(stmt_sqls, per_stmt_keys, &bound));
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_named_params_and_separates_anonymous_slots_across_batch() {
        let stmts = vec![
            "INSERT INTO t (a, b) VALUES (:id, ?);".to_string(),
            "SELECT * FROM t WHERE a = :id AND b = ?;".to_string(),
        ];

        let plan = collect_batch_prompt_plan(SqlDialect::Sqlite, &stmts);
        // :id (shared) + Stmt 1 ? + Stmt 2 ? = 3 prompt fields
        assert_eq!(plan.items.len(), 3);
        assert_eq!(plan.items[0].cache_key, ":id");
        assert_eq!(plan.items[1].label, "Stmt 1 · ? (#1)");
        assert_eq!(plan.items[2].label, "Stmt 2 · ? (#1)");

        let mut bound = HashMap::new();
        bound.insert(":id".to_string(), CellValue::Integer(7));
        bound.insert(
            plan.items[1].cache_key.clone(),
            CellValue::Text("one".into()),
        );
        bound.insert(
            plan.items[2].cache_key.clone(),
            CellValue::Text("two".into()),
        );

        let materialized = materialize_batch_params(stmts, plan.per_statement_keys, &bound);
        assert_eq!(
            materialized[0].1,
            vec![CellValue::Integer(7), CellValue::Text("one".into())]
        );
        assert_eq!(
            materialized[1].1,
            vec![CellValue::Integer(7), CellValue::Text("two".into())]
        );
    }
}

use super::catalog;

/// Supported SQL dialects for editor tooling (lexing, formatting, diagnostics, completion).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum SqlDialect {
    #[default]
    Sqlite,
    PostgreSql,
    MySql,
}

#[derive(Debug, Clone, Copy)]
pub struct FunctionDef {
    pub name: &'static str,
    pub signature: &'static str,
    pub insert_text: &'static str,
    pub cursor_back: usize,
}

/// Shared dialect contract consumed across formatter, diagnostics, and completion.
#[derive(Debug, Clone, Copy)]
pub struct SqlDialectConfig {
    pub dialect: SqlDialect,
    pub keywords: &'static [&'static str],
    pub functions: &'static [FunctionDef],
    pub statement_start_keywords: &'static [&'static str],
    pub post_table_clauses: &'static [&'static str],
}

impl SqlDialectConfig {
    pub fn is_keyword(&self, upper: &str) -> bool {
        catalog::is_sql_keyword_for(self.dialect, upper)
    }
}

impl SqlDialect {
    /// Maps a `DatabaseBackend::driver_id()` to its corresponding `SqlDialect`.
    pub fn from_driver_id(driver_id: &str) -> Self {
        match driver_id {
            "postgres" => Self::PostgreSql,
            "mysql" => Self::MySql,
            _ => Self::Sqlite,
        }
    }

    pub fn config(self) -> &'static SqlDialectConfig {
        catalog::config_for(self)
    }
}

#[cfg(test)]
mod tests {
    use super::SqlDialect;

    #[test]
    fn maps_driver_ids_to_sql_dialects() {
        assert_eq!(SqlDialect::from_driver_id("sqlite"), SqlDialect::Sqlite);
        assert_eq!(
            SqlDialect::from_driver_id("postgres"),
            SqlDialect::PostgreSql
        );
        assert_eq!(SqlDialect::from_driver_id("mysql"), SqlDialect::MySql);
        assert_eq!(SqlDialect::from_driver_id("unknown"), SqlDialect::Sqlite);
        assert_eq!(SqlDialect::Sqlite.config().dialect, SqlDialect::Sqlite);
        assert_eq!(
            SqlDialect::PostgreSql.config().dialect,
            SqlDialect::PostgreSql
        );
        assert_eq!(SqlDialect::MySql.config().dialect, SqlDialect::MySql);
    }
}

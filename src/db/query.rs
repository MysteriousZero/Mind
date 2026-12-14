use crate::db::metadata::ColumnMetadata;

#[derive(Debug, Clone, PartialEq)]
pub enum CellValue {
    Null,
    Integer(i64),
    Float(f64),
    Text(String),
    Bytes(Vec<u8>),
}

impl CellValue {
    pub fn display_text(&self) -> String {
        match self {
            Self::Null => "NULL".to_string(),
            Self::Integer(value) => value.to_string(),
            Self::Float(value) => value.to_string(),
            Self::Text(value) => value.clone(),
            Self::Bytes(value) => format!("<{} bytes>", value.len()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct QueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<CellValue>>,
    pub affected_rows: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDirection {
    Asc,
    Desc,
}

#[derive(Debug, Clone)]
pub struct TableQuery {
    pub table_name: String,
    pub limit: usize,
    pub offset: usize,
    pub sort_column: Option<String>,
    pub sort_direction: Option<SortDirection>,
    pub filter_where: Option<String>,
    pub search_text: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RowLocator {
    PrimaryKey(Vec<(String, CellValue)>),
    RowId(i64),
}

#[derive(Debug, Clone)]
pub struct TablePage {
    pub result: QueryResult,
    pub total_rows: usize,
    pub editable: bool,
    pub columns: Vec<ColumnMetadata>,
    pub row_locators: Vec<Option<RowLocator>>,
    pub read_only_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExplainPlanRow {
    pub id: i64,
    pub parent: i64,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqlStatementIssue {
    pub statement_offset: usize,
    pub token_offset: usize,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct ColumnMetadata {
    pub name: String,
    pub data_type: String,
    pub not_null: bool,
    pub default_value: Option<String>,
    pub primary_key_position: i32,
}

#[derive(Debug, Clone)]
pub struct ForeignKeyMetadata {
    pub id: i32,
    pub sequence: i32,
    pub referenced_table: String,
    pub from_column: String,
    pub to_column: Option<String>,
    pub on_update: String,
    pub on_delete: String,
}

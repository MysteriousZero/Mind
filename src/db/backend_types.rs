use crate::db::error::DbResult;
use crate::db::query::{CellValue, QueryResult};
use crate::db::schema::SchemaSnapshot;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntegrityCheckMode {
    Quick,
    Full,
}

impl IntegrityCheckMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Quick => "Quick Integrity Check",
            Self::Full => "Integrity Check",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegrityCheckReport {
    pub mode: IntegrityCheckMode,
    pub ok: bool,
    pub issues: Vec<String>,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForeignKeyViolation {
    pub table: String,
    pub rowid: Option<i64>,
    pub parent: String,
    pub fkid: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForeignKeyCheckReport {
    pub enforcement_enabled: bool,
    pub violations: Vec<ForeignKeyViolation>,
    pub duration_ms: u64,
}

#[derive(Debug, Clone)]
pub struct BackupReport {
    pub destination: PathBuf,
    pub bytes: u64,
    pub duration_ms: u64,
}

#[derive(Debug)]
pub struct RestoreReport {
    pub source: PathBuf,
    pub schema: DbResult<SchemaSnapshot>,
    pub duration_ms: u64,
}

#[derive(Debug, Clone)]
pub struct CsvImportRequest {
    pub table_name: String,
    pub create_table: bool,
    pub columns: Vec<(String, String)>,
    pub rows: Vec<Vec<CellValue>>,
}

#[derive(Debug)]
pub struct CsvImportReport {
    pub table_name: String,
    pub rows_imported: usize,
    pub created_table: bool,
    pub schema: DbResult<SchemaSnapshot>,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MaintenanceOperation {
    Analyze {
        target: Option<String>,
    },
    Vacuum {
        target: Option<String>,
    },
    VacuumAnalyze {
        target: Option<String>,
    },
    Reindex {
        target: Option<String>,
        concurrently: bool,
    },
    RefreshMaterializedView {
        view_name: String,
        concurrently: bool,
    },
}

#[derive(Debug, Clone)]
pub struct MaintenanceReport {
    pub sql_executed: String,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectionReportKind {
    DatabaseSize,
    TableAndIndexSizes,
    ActivityMonitor,
    IdleInTransaction,
    IndexUsage,
    UnusedIndexes,
    TableScanStats,
    LockAndBlocking,
}

#[derive(Debug, Clone)]
pub struct InspectionOutcome {
    pub summary: String,
    pub result: QueryResult,
    pub duration_ms: u64,
}

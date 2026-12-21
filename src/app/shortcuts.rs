pub use super::shortcuts_accel::{
    accel_from_key_event, apply_to_application, canonicalize_accel, event_matches_accel,
    find_duplicate_shortcut, format_accel_display,
};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutCategory {
    FileAndConnections,
    QueryAndEditor,
    ViewAndTools,
}

impl ShortcutCategory {
    pub const ALL: [Self; 3] = [
        Self::FileAndConnections,
        Self::QueryAndEditor,
        Self::ViewAndTools,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::FileAndConnections => "File & Connections",
            Self::QueryAndEditor => "Query & SQL Editor",
            Self::ViewAndTools => "View, Settings & Help",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ShortcutSpec {
    pub id: &'static str,
    pub action: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub category: ShortcutCategory,
    pub default_accel: &'static str,
}

pub const SHORTCUT_SPECS: &[ShortcutSpec] = &[
    ShortcutSpec {
        id: "open-connection",
        action: "win.open-connection",
        title: "Open",
        description: "Open a recent database file or saved server.",
        category: ShortcutCategory::FileAndConnections,
        default_accel: "<Primary>o",
    },
    ShortcutSpec {
        id: "connect-database",
        action: "win.connect-database",
        title: "Connect",
        description: "Connect to a SQLite, PostgreSQL, MySQL, or MongoDB database.",
        category: ShortcutCategory::FileAndConnections,
        default_accel: "<Primary>k",
    },
    ShortcutSpec {
        id: "close-database",
        action: "win.close-database",
        title: "Disconnect",
        description: "Disconnect the currently active database.",
        category: ShortcutCategory::FileAndConnections,
        default_accel: "<Primary>w",
    },
    ShortcutSpec {
        id: "quit",
        action: "app.quit",
        title: "Quit",
        description: "Exit the application.",
        category: ShortcutCategory::FileAndConnections,
        default_accel: "<Primary>q",
    },
    ShortcutSpec {
        id: "new-query",
        action: "win.new-query",
        title: "New Query Tab",
        description: "Create and focus a new SQL query tab.",
        category: ShortcutCategory::QueryAndEditor,
        default_accel: "<Primary>t",
    },
    ShortcutSpec {
        id: "close-query-tab",
        action: "win.close-query-tab",
        title: "Close Query Tab",
        description: "Close the active SQL query tab.",
        category: ShortcutCategory::QueryAndEditor,
        default_accel: "<Primary><Shift>w",
    },
    ShortcutSpec {
        id: "run-query",
        action: "win.run-query",
        title: "Execute Query",
        description: "Execute the SQL statement at the cursor.",
        category: ShortcutCategory::QueryAndEditor,
        default_accel: "<Primary>Return",
    },
    ShortcutSpec {
        id: "run-all-queries",
        action: "win.run-all-queries",
        title: "Execute All Queries",
        description: "Execute every SQL statement in the active tab sequentially.",
        category: ShortcutCategory::QueryAndEditor,
        default_accel: "<Primary><Shift>Return",
    },
    ShortcutSpec {
        id: "explain-query",
        action: "win.explain-query",
        title: "Explain Query",
        description: "Show the query execution plan in the results panel.",
        category: ShortcutCategory::QueryAndEditor,
        default_accel: "<Primary><Shift>e",
    },
    ShortcutSpec {
        id: "format-sql",
        action: "win.format-sql",
        title: "Format SQL",
        description: "Format SQL in the active editor using dialect rules.",
        category: ShortcutCategory::QueryAndEditor,
        default_accel: "<Primary><Shift>f",
    },
    ShortcutSpec {
        id: "find",
        action: "win.find",
        title: "Find",
        description: "Open the inline find bar in the active SQL tab.",
        category: ShortcutCategory::QueryAndEditor,
        default_accel: "<Primary>f",
    },
    ShortcutSpec {
        id: "replace",
        action: "win.replace",
        title: "Find and Replace",
        description: "Open the inline find and replace bar.",
        category: ShortcutCategory::QueryAndEditor,
        default_accel: "<Primary><Shift>h",
    },
    ShortcutSpec {
        id: "go-to-definition",
        action: "win.go-to-definition",
        title: "Go to Definition",
        description: "Navigate to the table, column, CTE, or object under cursor.",
        category: ShortcutCategory::QueryAndEditor,
        default_accel: "F12",
    },
    ShortcutSpec {
        id: "save-query",
        action: "win.save-query",
        title: "Save Query",
        description: "Save the active query for the current connection.",
        category: ShortcutCategory::QueryAndEditor,
        default_accel: "<Primary>s",
    },
    ShortcutSpec {
        id: "toggle-schema",
        action: "win.toggle-schema",
        title: "Toggle Schema Browser",
        description: "Show or hide the Database Explorer sidebar.",
        category: ShortcutCategory::ViewAndTools,
        default_accel: "",
    },
    ShortcutSpec {
        id: "toggle-results",
        action: "win.toggle-results",
        title: "Toggle Results Panel",
        description: "Show or hide the bottom results and history panel.",
        category: ShortcutCategory::ViewAndTools,
        default_accel: "",
    },
    ShortcutSpec {
        id: "toggle-editor-toolbar",
        action: "win.toggle-editor-toolbar",
        title: "Toggle Editor Toolbar",
        description: "Show or hide the floating SQL editor action bar.",
        category: ShortcutCategory::ViewAndTools,
        default_accel: "<Primary><Shift>b",
    },
    ShortcutSpec {
        id: "show-erd",
        action: "win.show-erd",
        title: "Schema Diagram",
        description: "Open or focus the interactive ERD diagram tab.",
        category: ShortcutCategory::ViewAndTools,
        default_accel: "<Primary><Shift>d",
    },
    ShortcutSpec {
        id: "show-history",
        action: "win.show-history",
        title: "Query History",
        description: "Open the Query History tab in the results panel.",
        category: ShortcutCategory::ViewAndTools,
        default_accel: "<Primary>h",
    },
    ShortcutSpec {
        id: "preferences",
        action: "win.preferences",
        title: "Preferences",
        description: "Open the Settings tab.",
        category: ShortcutCategory::ViewAndTools,
        default_accel: "<Primary>comma",
    },
    ShortcutSpec {
        id: "shortcuts",
        action: "win.shortcuts",
        title: "Keyboard Shortcuts",
        description: "Show all keyboard shortcuts and what they do.",
        category: ShortcutCategory::ViewAndTools,
        default_accel: "<Primary>slash",
    },
];

pub fn default_shortcuts_map() -> BTreeMap<String, String> {
    SHORTCUT_SPECS
        .iter()
        .map(|s| (s.id.to_string(), s.default_accel.to_string()))
        .collect()
}

pub fn spec_by_id(id: &str) -> Option<&'static ShortcutSpec> {
    SHORTCUT_SPECS.iter().find(|s| s.id == id)
}

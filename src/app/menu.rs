use gtk::Application;
use gtk::gio;
use gtk::prelude::*;

fn icon_item(label: &str, action: &str, icon_name: &str) -> gio::MenuItem {
    let item = gio::MenuItem::new(Some(label), Some(action));
    item.set_attribute_value("mind-icon", Some(&icon_name.to_variant()));
    item
}

fn append_icon_item(menu: &gio::Menu, label: &str, action: &str, icon_name: &str) {
    menu.append_item(&icon_item(label, action, icon_name));
}

fn append_icon_submenu(parent: &gio::Menu, label: &str, submenu: &gio::Menu, icon_name: &str) {
    let item = gio::MenuItem::new_submenu(Some(label), submenu);
    item.set_attribute_value("mind-icon", Some(&icon_name.to_variant()));
    parent.append_item(&item);
}

pub fn build_menu_model() -> gio::Menu {
    let menu = gio::Menu::new();

    // File
    let file_menu = gio::Menu::new();
    let db_section = gio::Menu::new();
    append_icon_item(&db_section, "Connect", "win.connect-database", "database");
    append_icon_item(&db_section, "Open", "win.open-connection", "folder");
    file_menu.append_section(None, &db_section);

    let quit_section = gio::Menu::new();
    append_icon_item(&quit_section, "Disconnect", "win.close-database", "x");
    append_icon_item(&quit_section, "Quit", "app.quit", "log-out");
    file_menu.append_section(None, &quit_section);
    append_icon_submenu(&menu, "File", &file_menu, "folder");

    // Database
    let database_menu = gio::Menu::new();
    let diagnostics_section = gio::Menu::new();
    append_icon_item(
        &diagnostics_section,
        "Integrity Check",
        "win.db-integrity-check",
        "shield-check",
    );
    append_icon_item(
        &diagnostics_section,
        "Quick Integrity Check",
        "win.db-quick-check",
        "check",
    );
    append_icon_item(
        &diagnostics_section,
        "Foreign-Key Check",
        "win.db-foreign-key-check",
        "key-round",
    );
    database_menu.append_section(None, &diagnostics_section);

    let maintenance_section = gio::Menu::new();
    append_icon_item(
        &maintenance_section,
        "Analyze",
        "win.db-analyze",
        "bar-chart-2",
    );
    append_icon_item(&maintenance_section, "Vacuum", "win.db-vacuum", "wrench");
    append_icon_item(
        &maintenance_section,
        "Vacuum & Analyze",
        "win.db-vacuum-analyze",
        "wand-sparkles",
    );
    append_icon_item(
        &maintenance_section,
        "Reindex",
        "win.db-reindex",
        "refresh-cw",
    );
    append_icon_item(
        &maintenance_section,
        "Refresh Materialized View",
        "win.db-refresh-matview",
        "refresh-cw",
    );
    database_menu.append_section(None, &maintenance_section);

    let admin_menu = gio::Menu::new();
    let admin_sizes = gio::Menu::new();
    append_icon_item(
        &admin_sizes,
        "Database Size",
        "win.db-inspect-size",
        "hard-drive",
    );
    append_icon_item(
        &admin_sizes,
        "Table & Index Sizes",
        "win.db-inspect-relations",
        "table",
    );
    admin_menu.append_section(None, &admin_sizes);

    let admin_sessions = gio::Menu::new();
    append_icon_item(
        &admin_sessions,
        "Active Connections & Queries",
        "win.db-inspect-activity",
        "activity",
    );
    append_icon_item(
        &admin_sessions,
        "Idle-in-Transaction Sessions",
        "win.db-inspect-idle-tx",
        "clock",
    );
    append_icon_item(
        &admin_sessions,
        "Locks & Blocking Queries",
        "win.db-inspect-locks",
        "lock",
    );
    admin_menu.append_section(None, &admin_sessions);

    let admin_indexes_tables = gio::Menu::new();
    append_icon_item(
        &admin_indexes_tables,
        "Table Scan Statistics",
        "win.db-inspect-table-scans",
        "bar-chart-2",
    );
    append_icon_item(
        &admin_indexes_tables,
        "Index Usage Statistics",
        "win.db-inspect-index-usage",
        "list",
    );
    append_icon_item(
        &admin_indexes_tables,
        "Unused Indexes",
        "win.db-inspect-unused-indexes",
        "list-tree",
    );
    admin_menu.append_section(None, &admin_indexes_tables);

    let admin_section = gio::Menu::new();
    append_icon_submenu(&admin_section, "Administration", &admin_menu, "activity");
    append_icon_item(
        &admin_section,
        "MongoDB Collections & Indexes…",
        "win.mongo-manage",
        "table",
    );
    database_menu.append_section(None, &admin_section);

    let data_section = gio::Menu::new();
    append_icon_item(&data_section, "Import CSV", "win.db-import-csv", "upload");
    append_icon_item(
        &data_section,
        "Backup Database",
        "win.db-backup",
        "download",
    );
    append_icon_item(
        &data_section,
        "Restore Database",
        "win.db-restore",
        "rotate-ccw",
    );
    database_menu.append_section(None, &data_section);
    append_icon_submenu(&menu, "Database", &database_menu, "database");

    // Query
    let query_menu = gio::Menu::new();
    let tab_section = gio::Menu::new();
    append_icon_item(&tab_section, "New Query Tab", "win.new-query", "plus");
    append_icon_item(&tab_section, "Close Query Tab", "win.close-query-tab", "x");
    query_menu.append_section(None, &tab_section);

    let exec_section = gio::Menu::new();
    append_icon_item(&exec_section, "Execute", "win.run-query", "play");
    append_icon_item(
        &exec_section,
        "Execute All",
        "win.run-all-queries",
        "fast-forward",
    );
    append_icon_item(
        &exec_section,
        "Explain Query",
        "win.explain-query",
        "list-tree",
    );
    append_icon_item(&exec_section, "Stop", "win.stop-query", "square");
    append_icon_item(
        &exec_section,
        "Format SQL",
        "win.format-sql",
        "wand-sparkles",
    );
    append_icon_item(&exec_section, "Find", "win.find", "search");
    append_icon_item(&exec_section, "Find and Replace", "win.replace", "replace");
    append_icon_item(
        &exec_section,
        "Go to Definition",
        "win.go-to-definition",
        "git-fork",
    );
    append_icon_item(&exec_section, "Save Query…", "win.save-query", "save");
    query_menu.append_section(None, &exec_section);

    let tx_section = gio::Menu::new();
    append_icon_item(&tx_section, "Begin Transaction", "win.tx-begin", "play");
    append_icon_item(&tx_section, "Commit", "win.tx-commit", "check");
    append_icon_item(&tx_section, "Rollback", "win.tx-rollback", "rotate-ccw");
    query_menu.append_section(None, &tx_section);

    append_icon_submenu(&menu, "Query", &query_menu, "code-2");

    // View
    let view_menu = gio::Menu::new();
    let panels_section = gio::Menu::new();
    append_icon_item(
        &panels_section,
        "Schema Browser",
        "win.toggle-schema",
        "panel-left",
    );
    append_icon_item(
        &panels_section,
        "Results Panel",
        "win.toggle-results",
        "panel-bottom",
    );
    append_icon_item(
        &panels_section,
        "Editor Toolbar",
        "win.toggle-editor-toolbar",
        "wrench",
    );
    view_menu.append_section(None, &panels_section);

    let zoom_section = gio::Menu::new();
    append_icon_item(&zoom_section, "Zoom In", "win.zoom-in", "zoom-in");
    append_icon_item(&zoom_section, "Zoom Out", "win.zoom-out", "zoom-out");
    append_icon_item(&zoom_section, "Reset Zoom", "win.zoom-reset", "maximize-2");
    view_menu.append_section(None, &zoom_section);

    let theme_section = gio::Menu::new();
    append_icon_item(&theme_section, "Toggle Theme", "win.toggle-theme", "sun");
    view_menu.append_section(None, &theme_section);
    append_icon_submenu(&menu, "View", &view_menu, "eye");

    // Settings
    append_icon_item(&menu, "Settings", "win.preferences", "settings");

    // Help
    let help_menu = gio::Menu::new();
    let shortcuts_section = gio::Menu::new();
    append_icon_item(&shortcuts_section, "Shortcuts", "win.shortcuts", "keyboard");
    help_menu.append_section(None, &shortcuts_section);
    append_icon_item(&help_menu, "About", "win.about", "info");
    append_icon_submenu(&menu, "Help", &help_menu, "help-circle");

    menu
}

pub fn install_app_menu(application: &Application) {
    let quit_action = gio::SimpleAction::new("quit", None);
    let app = application.clone();
    quit_action.connect_activate(move |_, _| {
        let windows = app.windows();
        if windows.is_empty() {
            app.quit();
        } else {
            for win in windows {
                win.close();
            }
        }
    });
    application.add_action(&quit_action);

    let menu = build_menu_model();
    application.set_menubar(Some(&menu));

    let prefs = crate::app::preferences::AppPreferences::load();
    crate::app::shortcuts::apply_to_application(application, &prefs.shortcuts);
}

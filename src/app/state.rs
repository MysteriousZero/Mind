use crate::app::preferences::AppPreferences;
use crate::db::backend::BackendCapabilities;
use crate::db::connections::ConnectionStore;
use crate::db::editor_session::EditorSessionStore;
use crate::db::history::HistoryStore;
use crate::db::registry::DriverRegistry;
use crate::services::query_service::DbSession;
use crate::ui::theme::ThemeManager;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub session: Rc<RefCell<Option<DbSession>>>,
    pub connection_key: Rc<RefCell<Option<String>>>,
    pub history: Rc<RefCell<Option<HistoryStore>>>,
    pub connections: Rc<RefCell<Option<ConnectionStore>>>,
    pub editor_session: Rc<RefCell<Option<EditorSessionStore>>>,
    pub driver_registry: Arc<DriverRegistry>,
    pub preferences: Rc<RefCell<AppPreferences>>,
    pub busy: Rc<Cell<bool>>,
    pub has_tabs: Rc<Cell<bool>>,
    pub theme: Rc<RefCell<ThemeManager>>,
    pub store_open_errors: Vec<String>,
}

impl AppState {
    pub fn new() -> Self {
        let mut store_open_errors = Vec::new();
        let history = match HistoryStore::open_default() {
            Ok(store) => Some(store),
            Err(error) => {
                let msg = format!("Query history store: {error}");
                eprintln!("Failed to open query history store: {error}");
                store_open_errors.push(msg);
                None
            }
        };
        let connections = match ConnectionStore::open_default() {
            Ok(store) => Some(store),
            Err(error) => {
                let msg = format!("Connection store: {error}");
                eprintln!("Failed to open connection store: {error}");
                store_open_errors.push(msg);
                None
            }
        };
        let editor_session = match EditorSessionStore::open_default() {
            Ok(store) => Some(store),
            Err(error) => {
                let msg = format!("Editor session store: {error}");
                eprintln!("Failed to open editor session store: {error}");
                store_open_errors.push(msg);
                None
            }
        };

        let preferences = AppPreferences::load();
        let theme = Rc::new(RefCell::new(ThemeManager::new(&preferences)));
        ThemeManager::install_system_listener(&theme);

        Self {
            session: Rc::new(RefCell::new(None)),
            connection_key: Rc::new(RefCell::new(None)),
            history: Rc::new(RefCell::new(history)),
            connections: Rc::new(RefCell::new(connections)),
            editor_session: Rc::new(RefCell::new(editor_session)),
            driver_registry: Arc::new(DriverRegistry::with_builtin_drivers()),
            preferences: Rc::new(RefCell::new(preferences)),
            busy: Rc::new(Cell::new(false)),
            has_tabs: Rc::new(Cell::new(false)),
            theme,
            store_open_errors,
        }
    }

    pub fn capabilities(&self) -> Option<BackendCapabilities> {
        self.session.borrow().as_ref().map(|s| s.capabilities())
    }
}

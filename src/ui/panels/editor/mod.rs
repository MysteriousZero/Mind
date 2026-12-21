mod build;
mod diagnostics;
mod session;
mod tab_builder;
mod tabs;
mod view_config;
mod workspace_tabs;

pub use build::build;

use self::tabs::EditorTab;
use self::view_config::apply_view_preferences;
use crate::app::preferences::AppPreferences;
use crate::app::shortcuts::format_accel_display;
use crate::db::connections::ConnectionProfile;
use crate::db::schema::SchemaSnapshot;
use crate::services::sql::definition::DefinitionTarget;
use crate::services::sql::diagnostics::SqlDiagnostic;
use crate::services::sql::dialect::SqlDialect;
use crate::ui::components::erd::{self, ErdWorkspaceTab};
use crate::ui::components::find_replace_bar::FindReplaceBar;
use crate::ui::components::sql_diagnostics_controller::{
    CursorDiagnosticCallback, ValidateBufferCallback,
};
use crate::ui::panels::settings::SettingsWorkspaceTab;
use crate::ui::theme::ThemeSnapshot;
use crate::ui::views::welcome::WelcomeView;
use gtk::prelude::*;
use gtk::{Box as GtkBox, Button, CssProvider, ScrolledWindow, Stack};
use sourceview5::prelude::*;
use sourceview5::{Buffer, StyleSchemeManager, View};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

pub(super) type CloseDirtyTabCallback =
    Rc<RefCell<Option<Rc<dyn Fn(String, Buffer, Rc<dyn Fn()>)>>>>;

type TabsChangedCallback = Rc<RefCell<Option<Rc<dyn Fn(bool)>>>>;
type VoidCallback = Rc<RefCell<Option<Rc<dyn Fn()>>>>;
type GoToDefinitionCallback = Rc<RefCell<Option<Rc<dyn Fn(Option<DefinitionTarget>)>>>>;
type ErdSelectTableCallback = Rc<RefCell<Option<Rc<dyn Fn(Option<String>)>>>>;
type ErdOpenTableCallback = Rc<RefCell<Option<Rc<dyn Fn(&str)>>>>;

#[derive(Clone)]
pub struct EditorPanel {
    pub root: Stack,
    tabs_scroll: ScrolledWindow,
    tabs_strip: GtkBox,
    pages_stack: Stack,
    action_bar: GtkBox,
    shortcut_tooltips: Vec<(Button, &'static str, &'static str)>,
    find_bar: FindReplaceBar,
    welcome: WelcomeView,
    tabs: Rc<RefCell<Vec<EditorTab>>>,
    erd_tab: Rc<RefCell<Option<ErdWorkspaceTab>>>,
    settings_tab: Rc<RefCell<Option<SettingsWorkspaceTab>>>,
    schema: Rc<RefCell<Option<SchemaSnapshot>>>,
    dialect: Rc<Cell<SqlDialect>>,
    is_mql: Rc<Cell<bool>>,
    preferences: Rc<RefCell<AppPreferences>>,
    editor_scheme: Rc<RefCell<String>>,
    font_css: CssProvider,
    suppress_session_dirty: Rc<Cell<bool>>,
    on_tabs_changed: TabsChangedCallback,
    on_session_dirty: VoidCallback,
    on_close_dirty_tab: CloseDirtyTabCallback,
    on_validate_buffer: ValidateBufferCallback,
    on_cursor_diagnostic: CursorDiagnosticCallback,
    on_go_to_definition: GoToDefinitionCallback,
    on_erd_select_table: ErdSelectTableCallback,
    on_erd_open_table: ErdOpenTableCallback,
}

impl EditorPanel {
    pub fn apply_theme(&self, snapshot: &ThemeSnapshot) {
        *self.editor_scheme.borrow_mut() = snapshot.editor_scheme.clone();
        erd::renderer::set_theme(snapshot.is_dark, snapshot.palette.as_ref());

        let style_manager = StyleSchemeManager::new();
        if let Some(scheme) = style_manager.scheme(&snapshot.editor_scheme) {
            for tab in self.tabs.borrow().iter() {
                tab.buffer.set_style_scheme(Some(&scheme));
            }
        }
        if let Some(erd) = self.erd_tab.borrow().as_ref() {
            erd.canvas.queue_draw();
        }
    }

    pub fn apply_preferences(&self, prefs: &AppPreferences) {
        *self.preferences.borrow_mut() = prefs.clone();
        let effective_pt =
            (prefs.editor_font_size as f64 * prefs.zoom_percent as f64 / 100.0).clamp(6.0, 48.0);
        self.font_css.load_from_string(&format!(
            "textview.sql-editor {{ font-size: {effective_pt:.1}pt; }}"
        ));
        for tab in self.tabs.borrow().iter() {
            apply_view_preferences(&tab.view, prefs);
        }
        if self.is_sql_tab_active() {
            self.action_bar.set_visible(prefs.show_editor_toolbar);
        }
        for (button, shortcut_id, base_label) in &self.shortcut_tooltips {
            let accel = prefs.shortcut_for(shortcut_id);
            if accel.trim().is_empty() {
                button.set_tooltip_text(Some(base_label));
            } else {
                button.set_tooltip_text(Some(&format!(
                    "{base_label} ({})",
                    format_accel_display(&accel)
                )));
            }
        }
    }

    fn is_sql_tab_active(&self) -> bool {
        let Some(active) = self.pages_stack.visible_child() else {
            return false;
        };
        self.tabs
            .borrow()
            .iter()
            .any(|tab| tab.page.upcast_ref::<gtk::Widget>() == &active)
    }

    pub(super) fn ensure_tab_visible(&self, tab_widget: &GtkBox) {
        let scroll = self.tabs_scroll.clone();
        let strip = self.tabs_strip.clone();
        let widget = tab_widget.clone();
        gtk::glib::idle_add_local_once(move || {
            let Some(bounds) = widget.compute_bounds(&strip) else {
                return;
            };
            let adj = scroll.hadjustment();
            let view_start = adj.value();
            let view_width = adj.page_size();
            if view_width <= 0.0 {
                return;
            }
            let left = bounds.x() as f64;
            let right = (bounds.x() + bounds.width()) as f64;
            if left < view_start {
                adj.set_value(left.max(adj.lower()));
            } else if right > view_start + view_width {
                let max_val = (adj.upper() - view_width).max(adj.lower());
                adj.set_value((right - view_width).min(max_val));
            }
        });
    }

    pub fn set_schema(&self, schema: Option<&SchemaSnapshot>) {
        *self.schema.borrow_mut() = schema.cloned();
        if let Some(erd) = self.erd_tab.borrow().as_ref() {
            erd.canvas.set_schema(schema);
        }
    }

    pub fn set_driver_id(&self, driver_id: &str) {
        let mql = driver_id == "mongodb";
        self.is_mql.set(mql);
        self.dialect.set(SqlDialect::from_driver_id(driver_id));
        for tab in self.tabs.borrow().iter() {
            self::view_config::set_buffer_language(&tab.buffer, mql);
        }
    }

    pub fn is_mql(&self) -> bool {
        self.is_mql.get()
    }

    pub fn dialect(&self) -> SqlDialect {
        self.dialect.get()
    }

    pub fn set_on_erd_select_table(&self, handler: impl Fn(Option<String>) + 'static) {
        *self.on_erd_select_table.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn set_on_erd_open_table(&self, handler: impl Fn(&str) + 'static) {
        *self.on_erd_open_table.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn set_on_validate_buffer(
        &self,
        handler: impl Fn(Buffer, u64, Vec<(usize, String)>, HashSet<String>) + 'static,
    ) {
        *self.on_validate_buffer.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn set_on_cursor_diagnostic(&self, handler: impl Fn(Option<SqlDiagnostic>) + 'static) {
        *self.on_cursor_diagnostic.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn set_on_go_to_definition(&self, handler: impl Fn(Option<DefinitionTarget>) + 'static) {
        *self.on_go_to_definition.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn has_tabs(&self) -> bool {
        !self.tabs.borrow().is_empty()
    }

    pub fn set_connected(&self, connected: bool) {
        self.welcome.set_connected(connected);
    }

    pub fn set_recent_connections(&self, profiles: &[ConnectionProfile]) {
        self.welcome.set_recent_connections(profiles);
    }

    pub fn set_on_open_recent(&self, handler: impl Fn(&ConnectionProfile) + 'static) {
        self.welcome.set_on_open_recent(handler);
    }

    pub fn set_on_tabs_changed(&self, handler: impl Fn(bool) + 'static) {
        *self.on_tabs_changed.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn set_on_session_dirty(&self, handler: impl Fn() + 'static) {
        *self.on_session_dirty.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn set_on_close_dirty_tab(&self, handler: impl Fn(String, Buffer, Rc<dyn Fn()>) + 'static) {
        *self.on_close_dirty_tab.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn ensure_tab_open(&self) {
        if !self.has_tabs() {
            self.new_tab();
        }
    }

    pub fn open_find(&self) {
        if let Some(target) = self.active_sql_target() {
            self.find_bar.set_target(Some(target));
            self.find_bar.open(false);
        }
    }

    pub fn open_replace(&self) {
        if let Some(target) = self.active_sql_target() {
            self.find_bar.set_target(Some(target));
            self.find_bar.open(true);
        }
    }

    fn active_sql_target(&self) -> Option<(Buffer, View)> {
        if let Some(active) = self.pages_stack.visible_child()
            && let Some(found) = self
                .tabs
                .borrow()
                .iter()
                .find(|tab| tab.page.upcast_ref::<gtk::Widget>() == &active)
                .map(|tab| (tab.buffer.clone(), tab.view.clone()))
        {
            return Some(found);
        }
        let first = self
            .tabs
            .borrow()
            .first()
            .map(|tab| (tab.page.clone(), tab.buffer.clone(), tab.view.clone()));
        if let Some((page, buffer, view)) = first {
            self.select_page(&page);
            return Some((buffer, view));
        }
        None
    }

    pub fn active_buffer(&self) -> Option<Buffer> {
        let active = self.pages_stack.visible_child()?;
        let tabs = self.tabs.borrow();
        tabs.iter()
            .find(|tab| tab.page.upcast_ref::<gtk::Widget>() == &active)
            .map(|tab| tab.buffer.clone())
    }

    pub fn active_tab_title(&self) -> Option<String> {
        let active = self.pages_stack.visible_child()?;
        let tabs = self.tabs.borrow();
        tabs.iter()
            .find(|tab| tab.page.upcast_ref::<gtk::Widget>() == &active)
            .map(|tab| tab.title.clone())
    }
}

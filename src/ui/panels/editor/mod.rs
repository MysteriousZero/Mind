mod session;
mod tabs;
mod view_config;
mod workspace_tabs;

use self::tabs::EditorTab;
use self::view_config::{apply_view_preferences, floating_action_button};
use crate::app::preferences::AppPreferences;
use crate::app::shortcuts::format_accel_display;
use crate::db::connections::ConnectionProfile;
use crate::db::query::SqlStatementIssue;
use crate::db::schema::SchemaSnapshot;
use crate::services::sql::definition::{self, DefinitionTarget};
use crate::services::sql::diagnostics::{SqlDiagnostic, clamp_to_char_boundary};
use crate::services::sql::dialect::SqlDialect;
use crate::ui::components::erd::{self, ErdWorkspaceTab};
use crate::ui::components::find_replace_bar::FindReplaceBar;
use crate::ui::components::icon;
use crate::ui::components::sql_diagnostics_controller::{
    CursorDiagnosticCallback, ValidateBufferCallback,
};
use crate::ui::panels::settings::SettingsWorkspaceTab;
use crate::ui::theme::ThemeSnapshot;
use crate::ui::views::welcome::{self, WelcomeView};
use gtk::prelude::*;
use gtk::{
    Align, Box as GtkBox, Button, CssProvider, Orientation, Overlay, PolicyType, ScrolledWindow,
    Separator, Stack, gdk,
};
use sourceview5::prelude::*;
use sourceview5::{Buffer, StyleSchemeManager, View};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

type CloseDirtyTabCallback = Rc<RefCell<Option<Rc<dyn Fn(String, Buffer, Rc<dyn Fn()>)>>>>;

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

    pub fn trigger_go_to_definition(&self) {
        let Some(active) = self.pages_stack.visible_child() else {
            return;
        };
        let active_tab = self
            .tabs
            .borrow()
            .iter()
            .find(|tab| tab.page.upcast_ref::<gtk::Widget>() == &active)
            .cloned();
        if let Some(tab) = active_tab {
            let iter = tab.buffer.iter_at_mark(&tab.buffer.get_insert());
            self.go_to_definition_at_iter(&tab.buffer, &tab.view, &iter);
        }
    }

    pub(super) fn go_to_definition_at_iter(
        &self,
        buffer: &Buffer,
        view: &View,
        iter: &gtk::TextIter,
    ) {
        let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false);
        let char_offset = iter.offset().max(0) as usize;
        let byte_offset = text
            .char_indices()
            .nth(char_offset)
            .map(|(idx, _)| idx)
            .unwrap_or(text.len());
        let target = {
            let schema = self.schema.borrow();
            if self.is_mql.get() {
                crate::services::mql::resolve_mql_definition(
                    text.as_str(),
                    byte_offset,
                    schema.as_ref(),
                )
            } else {
                definition::resolve_definition(
                    self.dialect.get(),
                    text.as_str(),
                    byte_offset,
                    schema.as_ref(),
                )
            }
        };
        if let Some(DefinitionTarget::Cte {
            byte_offset: def_byte,
            ..
        }) = &target
        {
            let clamped = clamp_to_char_boundary(text.as_str(), *def_byte);
            let def_char = text[..clamped].chars().count() as i32;
            let mut target_iter = buffer.iter_at_offset(def_char);
            buffer.place_cursor(&target_iter);
            view.scroll_to_iter(&mut target_iter, 0.15, false, 0.0, 0.0);
            view.grab_focus();
        }
        if let Some(cb) = self.on_go_to_definition.borrow().as_ref() {
            cb(target);
        }
    }

    pub fn revalidate_all_tabs(&self) {
        let tabs: Vec<EditorTab> = self.tabs.borrow().clone();
        for tab in tabs {
            tab.diagnostics.schedule();
        }
    }

    pub fn apply_buffer_sqlite_issues(
        &self,
        buffer: &Buffer,
        expected_revision: u64,
        issues: Vec<SqlStatementIssue>,
        pending_objects: &HashSet<String>,
    ) {
        let maybe_tab = self
            .tabs
            .borrow()
            .iter()
            .find(|tab| &tab.buffer == buffer)
            .cloned();
        if let Some(tab) = maybe_tab {
            tab.diagnostics
                .apply_sqlite_issues(expected_revision, issues, pending_objects);
        }
    }

    pub fn reveal_execution_error(&self, buffer: &Buffer, diag: SqlDiagnostic, jump_cursor: bool) {
        let maybe_tab = self
            .tabs
            .borrow()
            .iter()
            .find(|tab| &tab.buffer == buffer)
            .cloned();
        let Some(tab) = maybe_tab else {
            return;
        };

        self.select_page(&tab.page);
        let start_byte = diag.start_byte;
        tab.diagnostics.show_execution_diagnostic(diag);

        if jump_cursor {
            let full_sql = tab
                .buffer
                .text(&tab.buffer.start_iter(), &tab.buffer.end_iter(), false);
            let clamped = clamp_to_char_boundary(full_sql.as_str(), start_byte);
            let char_off = full_sql[..clamped].chars().count() as i32;
            let mut iter = tab.buffer.iter_at_offset(char_off);
            tab.buffer.place_cursor(&iter);
            tab.view.scroll_to_iter(&mut iter, 0.2, false, 0.0, 0.0);
            tab.view.grab_focus();
        }
    }

    pub(super) fn is_active_buffer(&self, buffer: &Buffer) -> bool {
        let Some(active) = self.pages_stack.visible_child() else {
            return false;
        };
        self.tabs
            .borrow()
            .iter()
            .any(|tab| tab.page.upcast_ref::<gtk::Widget>() == &active && &tab.buffer == buffer)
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

fn sync_tab_scroll_buttons(adj: &gtk::Adjustment, prev_btn: &Button, next_btn: &Button) {
    let overflow = adj.upper() > adj.page_size() + 1.0;
    prev_btn.set_visible(overflow);
    next_btn.set_visible(overflow);
    if overflow {
        prev_btn.set_sensitive(adj.value() > adj.lower() + 0.5);
        next_btn.set_sensitive(adj.value() + adj.page_size() < adj.upper() - 0.5);
    }
}

pub fn build() -> EditorPanel {
    let tab_bar = GtkBox::new(Orientation::Horizontal, 4);
    tab_bar.add_css_class("editor-tab-bar");

    let prev_tabs_button = Button::new();
    prev_tabs_button.set_child(Some(&icon::sized_image("chevron-left", 14)));
    prev_tabs_button.set_tooltip_text(Some("Previous tabs"));
    prev_tabs_button.add_css_class("flat");
    prev_tabs_button.add_css_class("tab-nav-button");
    prev_tabs_button.set_valign(Align::Center);
    prev_tabs_button.set_visible(false);

    let tabs_strip = GtkBox::new(Orientation::Horizontal, 2);
    let tabs_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::External)
        .vscrollbar_policy(PolicyType::Never)
        .propagate_natural_width(false)
        .hexpand(true)
        .child(&tabs_strip)
        .build();

    let next_tabs_button = Button::new();
    next_tabs_button.set_child(Some(&icon::sized_image("chevron-right", 14)));
    next_tabs_button.set_tooltip_text(Some("Next tabs"));
    next_tabs_button.add_css_class("flat");
    next_tabs_button.add_css_class("tab-nav-button");
    next_tabs_button.set_valign(Align::Center);
    next_tabs_button.set_visible(false);

    let adj = tabs_scroll.hadjustment();
    {
        let prev = prev_tabs_button.clone();
        let next = next_tabs_button.clone();
        adj.connect_changed(move |a| sync_tab_scroll_buttons(a, &prev, &next));
    }
    {
        let prev = prev_tabs_button.clone();
        let next = next_tabs_button.clone();
        adj.connect_value_changed(move |a| sync_tab_scroll_buttons(a, &prev, &next));
    }
    {
        let adj_prev = adj.clone();
        prev_tabs_button.connect_clicked(move |_| {
            let step = (adj_prev.page_size() * 0.55).max(120.0);
            adj_prev.set_value((adj_prev.value() - step).max(adj_prev.lower()));
        });
    }
    {
        let adj_next = adj.clone();
        next_tabs_button.connect_clicked(move |_| {
            let step = (adj_next.page_size() * 0.55).max(120.0);
            let max_val = (adj_next.upper() - adj_next.page_size()).max(adj_next.lower());
            adj_next.set_value((adj_next.value() + step).min(max_val));
        });
    }

    let new_tab_button = Button::new();
    new_tab_button.set_child(Some(&icon::sized_image("plus", 14)));
    new_tab_button.set_tooltip_text(Some("New query tab (Ctrl+T)"));
    new_tab_button.add_css_class("flat");
    new_tab_button.add_css_class("tab-add-button");
    new_tab_button.set_valign(Align::Center);
    new_tab_button.set_action_name(Some("win.new-query"));

    tab_bar.append(&prev_tabs_button);
    tab_bar.append(&tabs_scroll);
    tab_bar.append(&next_tabs_button);
    tab_bar.append(&new_tab_button);

    let pages_stack = Stack::new();
    pages_stack.set_hexpand(true);
    pages_stack.set_vexpand(true);

    let action_bar = GtkBox::new(Orientation::Horizontal, 2);
    action_bar.add_css_class("editor-floating-actions");
    action_bar.set_halign(Align::End);
    action_bar.set_valign(Align::End);
    action_bar.set_margin_end(14);
    action_bar.set_margin_bottom(14);

    let save_button = floating_action_button("save", "Save query (Ctrl+S)", "win.save-query");
    let format_button = floating_action_button(
        "wand-sparkles",
        "Format SQL (Ctrl+Shift+F)",
        "win.format-sql",
    );
    let explain_button = floating_action_button(
        "list-tree",
        "Explain query plan (Ctrl+Shift+E)",
        "win.explain-query",
    );
    let stop_button = floating_action_button("square", "Stop query", "win.stop-query");
    let run_all_button = floating_action_button(
        "fast-forward",
        "Execute all queries (Ctrl+Shift+Enter)",
        "win.run-all-queries",
    );
    let run_button = floating_action_button("play", "Execute query (Ctrl+Enter)", "win.run-query");

    action_bar.append(&save_button);
    action_bar.append(&format_button);
    action_bar.append(&explain_button);
    action_bar.append(&stop_button);
    action_bar.append(&run_all_button);
    action_bar.append(&run_button);

    let pages_overlay = Overlay::new();
    pages_overlay.set_hexpand(true);
    pages_overlay.set_vexpand(true);
    pages_overlay.set_child(Some(&pages_stack));
    pages_overlay.add_overlay(&action_bar);

    let find_bar = FindReplaceBar::build();

    let tabs_container = GtkBox::new(Orientation::Vertical, 0);
    tabs_container.set_hexpand(true);
    tabs_container.set_vexpand(true);
    tabs_container.append(&tab_bar);
    tabs_container.append(&Separator::new(Orientation::Horizontal));
    tabs_container.append(&find_bar.root);
    tabs_container.append(&pages_overlay);

    let welcome = welcome::build();

    let stack = Stack::new();
    stack.set_hexpand(true);
    stack.set_vexpand(true);
    stack.add_named(&welcome.root, Some("empty"));
    stack.add_named(&tabs_container, Some("tabs"));
    stack.set_visible_child_name("empty");

    let tabs: Rc<RefCell<Vec<EditorTab>>> = Rc::new(RefCell::new(Vec::new()));
    let erd_tab: Rc<RefCell<Option<ErdWorkspaceTab>>> = Rc::new(RefCell::new(None));
    let settings_tab: Rc<RefCell<Option<SettingsWorkspaceTab>>> = Rc::new(RefCell::new(None));
    let schema: Rc<RefCell<Option<SchemaSnapshot>>> = Rc::new(RefCell::new(None));
    let dialect: Rc<Cell<SqlDialect>> = Rc::new(Cell::new(SqlDialect::default()));
    let is_mql: Rc<Cell<bool>> = Rc::new(Cell::new(false));
    let editor_scheme = Rc::new(RefCell::new("Adwaita".to_string()));
    let font_css = CssProvider::new();
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &font_css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
        );
    }

    let shortcut_tooltips = vec![
        (new_tab_button.clone(), "new-query", "New query tab"),
        (save_button, "save-query", "Save query"),
        (format_button, "format-sql", "Format SQL"),
        (explain_button, "explain-query", "Explain query plan"),
        (run_all_button, "run-all-queries", "Execute all queries"),
        (run_button, "run-query", "Execute query"),
    ];

    EditorPanel {
        root: stack,
        tabs_scroll,
        tabs_strip,
        pages_stack,
        action_bar,
        shortcut_tooltips,
        find_bar,
        welcome,
        tabs,
        erd_tab,
        settings_tab,
        schema,
        dialect,
        is_mql,
        preferences: Rc::new(RefCell::new(AppPreferences::default())),
        editor_scheme,
        font_css,
        suppress_session_dirty: Rc::new(Cell::new(false)),
        on_tabs_changed: Rc::new(RefCell::new(None)),
        on_session_dirty: Rc::new(RefCell::new(None)),
        on_close_dirty_tab: Rc::new(RefCell::new(None)),
        on_validate_buffer: Rc::new(RefCell::new(None)),
        on_cursor_diagnostic: Rc::new(RefCell::new(None)),
        on_go_to_definition: Rc::new(RefCell::new(None)),
        on_erd_select_table: Rc::new(RefCell::new(None)),
        on_erd_open_table: Rc::new(RefCell::new(None)),
    }
}

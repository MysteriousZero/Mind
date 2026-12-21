use super::EditorPanel;
use super::tabs::EditorTab;
use super::view_config::floating_action_button;
use crate::app::preferences::AppPreferences;
use crate::db::schema::SchemaSnapshot;
use crate::services::sql::dialect::SqlDialect;
use crate::ui::components::erd::ErdWorkspaceTab;
use crate::ui::components::find_replace_bar::FindReplaceBar;
use crate::ui::components::icon;
use crate::ui::panels::settings::SettingsWorkspaceTab;
use crate::ui::views::welcome;
use gtk::prelude::*;
use gtk::{
    Align, Box as GtkBox, Button, CssProvider, Orientation, Overlay, PolicyType, ScrolledWindow,
    Separator, Stack, gdk,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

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

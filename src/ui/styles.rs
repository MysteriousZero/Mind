use gtk::CssProvider;
use gtk::gdk::Display;

const APP_CSS: &str = "
@define-color accent_color #3584e4;
@define-color accent_bg_color #3584e4;
@define-color accent_fg_color #ffffff;
@define-color window_bg_color @theme_bg_color;
@define-color window_fg_color @theme_fg_color;
@define-color view_bg_color @theme_base_color;
@define-color view_fg_color @theme_text_color;
@define-color headerbar_bg_color @theme_bg_color;
@define-color headerbar_fg_color @theme_fg_color;
@define-color sidebar_bg_color @theme_bg_color;
@define-color sidebar_fg_color @theme_fg_color;
@define-color card_bg_color @theme_base_color;
@define-color mind_ok_color #26a269;
@define-color mind_warn_color #e66100;
@define-color mind_error_color #c01c28;

headerbar {
    min-height: 0;
    padding: 0px 6px;
    margin: 0;
}

headerbar > box {
    min-height: 0;
    padding: 0;
}

headerbar button:not(.minimize):not(.maximize):not(.close),
headerbar dropdown {
    min-height: 0;
    padding: 3px 6px;
    margin: 0;
}

headerbar windowcontrols button,
headerbar windowcontrols button:hover,
headerbar windowcontrols button:active,
headerbar windowcontrols button:checked,
headerbar windowcontrols button:backdrop {
    min-height: 0;
    padding: 0;
    margin: 0;
    background-color: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
}

headerbar windowcontrols.end > button:last-child {
    padding-right: 6px;
}

headerbar image {
    -gtk-icon-size: 16px;
}

headerbar button.panel-toggle-active,
headerbar button.panel-toggle-active image {
    color: @accent_color;
}

.panel-title {
    font-weight: 700;
    font-size: 0.92em;
    letter-spacing: 0.02em;
}

textview.sql-editor {
    font-family: 'JetBrainsMono Nerd Font', 'JetBrains Mono', 'Fira Code', monospace;
    font-size: 11pt;
}

.editor-tab-bar {
    padding: 3px 6px;
}

.editor-tab {
    padding: 3px 8px;
    border-radius: 6px;
    border: 1px solid transparent;
    opacity: 0.78;
}

.editor-tab:hover {
    background-color: alpha(currentColor, 0.06);
    opacity: 1.0;
}

.editor-tab.active {
    background-color: alpha(currentColor, 0.11);
    opacity: 1.0;
    font-weight: 600;
}

.tab-close-button,
.tab-add-button,
.tab-nav-button {
    min-height: 0;
    min-width: 0;
    padding: 3px;
    border-radius: 5px;
}

.tab-dirty-dot {
    color: @accent_color;
    font-size: 13px;
    line-height: 1;
}

.find-replace-bar {
    padding: 6px 10px;
    background-color: @headerbar_bg_color;
    border-bottom: 1px solid alpha(currentColor, 0.12);
}

.find-option-btn {
    min-height: 24px;
    min-width: 24px;
    padding: 2px 6px;
    border-radius: 5px;
    font-size: 12px;
}

.settings-card {
    background-color: @card_bg_color;
    border: 1px solid alpha(currentColor, 0.12);
    border-radius: 10px;
    padding: 14px 16px;
}

.shortcut-keycap {
    background-color: alpha(currentColor, 0.08);
    border: 1px solid alpha(currentColor, 0.16);
    border-radius: 6px;
    padding: 3px 8px;
    font-size: 0.88em;
    font-weight: 600;
}

.app-menu-popover contents {
    padding: 4px;
}

.app-menu-row {
    min-height: 28px;
    padding: 4px 10px;
    border-radius: 6px;
    font-weight: normal;
}

.editor-floating-actions {
    background-color: @card_bg_color;
    border: 1px solid alpha(currentColor, 0.14);
    border-radius: 10px;
    padding: 3px;
    box-shadow: 0 2px 8px alpha(black, 0.16);
}

.editor-floating-actions button {
    min-height: 0;
    min-width: 0;
    padding: 5px 7px;
    border-radius: 7px;
}

listview.schema-tree > row {
    padding: 2px 6px;
    margin: 1px 6px;
    border-radius: 6px;
}

.sql-definition {
    padding: 8px 10px;
    border-radius: 6px;
    background: alpha(currentColor, 0.05);
    font-size: 0.9em;
}

.results-toolbar {
    padding: 3px 8px;
}

.results-toolbar stackswitcher > button {
    min-height: 0;
    min-width: 0;
    padding: 3px 10px;
    font-size: 0.88em;
}

.results-toolbar button {
    min-height: 0;
    min-width: 0;
    padding: 3px 6px;
}

.results-subbar {
    padding: 2px 8px 2px 12px;
}

.results-subbar button {
    min-height: 0;
    min-width: 0;
    padding: 2px 8px;
    font-size: 0.88em;
}

columnview.results-table header button {
    border-radius: 0;
    border-right: 1px solid alpha(currentColor, 0.12);
    border-bottom: 1px solid alpha(currentColor, 0.14);
    background: alpha(currentColor, 0.05);
    box-shadow: none;
    font-weight: 600;
    padding: 6px 10px;
}

columnview.results-table row {
    border-bottom: 1px solid alpha(currentColor, 0.09);
}

columnview.results-table row:hover:not(:selected) {
    background-color: alpha(currentColor, 0.04);
}

columnview.results-table cell {
    border-right: 1px solid alpha(currentColor, 0.09);
}

.cell-null {
    font-style: italic;
    opacity: 0.52;
}

.cell-numeric {
    font-variant-numeric: tabular-nums;
}

.cell-blob {
    font-family: monospace;
    opacity: 0.72;
}

entry.cell-inline-editor {
    min-height: 0;
    padding: 3px 8px;
    border-radius: 3px;
    background-color: @view_bg_color;
    box-shadow: inset 0 0 0 1px @accent_bg_color;
}

textview.cell-multiline-editor {
    padding: 6px;
}

popover.sql-completion-popover > contents {
    padding: 4px;
}

listview.sql-completion-list {
    background: transparent;
}

listview.sql-completion-list > row {
    border-radius: 4px;
}

.status-bar {
    font-size: 0.88em;
}

button.status-tx-btn {
    min-height: 0;
    min-width: 0;
    padding: 0 6px;
    font-size: 0.84em;
}

menubutton.connection-switcher-btn,
menubutton.connection-switcher-btn > button {
    min-height: 0;
    min-width: 0;
    padding: 0 4px;
    background: transparent;
    box-shadow: none;
    font-weight: 400;
}

menubutton.connection-switcher-btn > button:hover {
    text-decoration: underline;
}

.connection-row > button {
    min-height: 0;
    padding: 4px 6px;
}

.welcome-recent-btn {
    min-height: 0;
    padding: 6px 10px;
}

.schema-row-action {
    min-height: 0;
    min-width: 0;
    padding: 2px 4px;
}

.plan-row {
    padding: 4px 8px;
    border-radius: 4px;
}

.plan-row:hover {
    background-color: alpha(currentColor, 0.04);
}

.plan-badge {
    font-size: 0.78em;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 4px;
}

.plan-badge-ok {
    color: @mind_ok_color;
    background-color: alpha(@mind_ok_color, 0.14);
}

.plan-badge-warn {
    color: @mind_warn_color;
    background-color: alpha(@mind_warn_color, 0.14);
}

.error-label {
    color: @mind_error_color;
}

.plan-badge-info {
    background-color: alpha(currentColor, 0.08);
}

.dbms-tab-bar {
    padding: 4px;
    border-radius: 10px;
    background-color: alpha(currentColor, 0.05);
    border: 1px solid alpha(currentColor, 0.10);
}

button.dbms-tab {
    min-height: 0;
    min-width: 0;
    padding: 8px 6px;
    border-radius: 7px;
    background: transparent;
    box-shadow: none;
    border: 1px solid transparent;
    opacity: 0.78;
}

button.dbms-tab:hover {
    background-color: alpha(currentColor, 0.06);
    opacity: 1.0;
}

button.dbms-tab:checked {
    background-color: @card_bg_color;
    border-color: alpha(@accent_color, 0.45);
    box-shadow: 0 1px 3px alpha(#000000, 0.12);
    opacity: 1.0;
    font-weight: 600;
}

button.dbms-tab-muted {
    min-height: 0;
    min-width: 0;
    padding: 8px 6px;
    border-radius: 7px;
    background: transparent;
    box-shadow: none;
    border: 1px solid transparent;
    opacity: 0.38;
}

button.dbms-tab-muted:hover {
    background-color: alpha(currentColor, 0.03);
    opacity: 0.52;
}

switch.view-switch {
    min-height: 20px;
    min-width: 36px;
    margin: 1px 0;
}

switch.view-switch > slider {
    min-width: 16px;
    min-height: 16px;
    margin: 2px;
}

button.view-zoom-btn {
    min-height: 22px;
    min-width: 24px;
    padding: 1px 5px;
}

button.view-zoom-value {
    min-height: 22px;
    min-width: 44px;
    padding: 1px 4px;
    font-size: 0.92em;
    font-variant-numeric: tabular-nums;
}

button.view-appearance-btn {
    min-height: 24px;
    padding: 2px 6px;
    font-size: 0.88em;
}
";

pub fn install() {
    let css_provider = CssProvider::new();
    css_provider.load_from_string(APP_CSS);

    if let Some(display) = Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &css_provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

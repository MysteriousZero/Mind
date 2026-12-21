use crate::app::preferences::AppPreferences;
use crate::ui::components::icon;
use gtk::Button;
use gtk::prelude::*;
use sourceview5::prelude::*;
use sourceview5::{Buffer, LanguageManager, StyleSchemeManager, View};

pub(super) fn set_buffer_language(buffer: &Buffer, is_mql: bool) {
    let language_manager = LanguageManager::new();
    let lang = if is_mql {
        language_manager
            .language("js")
            .or_else(|| language_manager.language("json"))
    } else {
        language_manager.language("sql")
    };
    buffer.set_language(lang.as_ref());
    buffer.set_highlight_syntax(lang.is_some());
}

pub(super) fn create_sql_buffer(scheme_name: &str) -> Buffer {
    let buffer = Buffer::new(None);
    buffer.set_highlight_matching_brackets(true);
    set_buffer_language(&buffer, false);

    let style_manager = StyleSchemeManager::new();
    if let Some(scheme) = style_manager.scheme(scheme_name) {
        buffer.set_style_scheme(Some(&scheme));
    }

    buffer
}

pub(super) fn create_sql_view(buffer: &Buffer) -> View {
    let editor = View::with_buffer(buffer);

    editor.add_css_class("sql-editor");
    editor.set_monospace(true);
    editor.set_show_line_numbers(true);
    editor.set_highlight_current_line(true);
    editor.set_auto_indent(true);
    editor.set_indent_width(4);
    editor.set_tab_width(4);

    editor.set_show_line_marks(true);
    editor.set_insert_spaces_instead_of_tabs(true);
    editor.set_indent_on_tab(true);
    editor.set_top_margin(8);
    editor.set_bottom_margin(48);
    editor.set_left_margin(4);

    editor
}

pub(super) fn apply_view_preferences(view: &View, prefs: &AppPreferences) {
    view.set_tab_width(prefs.tab_width);
    view.set_indent_width(prefs.tab_width as i32);
    view.set_insert_spaces_instead_of_tabs(prefs.insert_spaces);
    view.set_show_line_numbers(prefs.show_line_numbers);
    view.set_highlight_current_line(prefs.highlight_current_line);
    view.set_auto_indent(prefs.auto_indent);
}

pub(super) fn floating_action_button(icon_name: &str, tooltip: &str, action_name: &str) -> Button {
    let button = Button::new();
    button.set_child(Some(&icon::image(icon_name)));
    button.set_tooltip_text(Some(tooltip));
    button.add_css_class("flat");
    button.set_action_name(Some(action_name));
    button
}

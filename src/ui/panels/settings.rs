use crate::app::preferences::{
    ALLOWED_PAGE_SIZES, ALLOWED_TAB_WIDTHS, AppPreferences, DEFAULT_EDITOR_FONT_SIZE,
    MAX_EDITOR_FONT_SIZE, MIN_EDITOR_FONT_SIZE,
};
use crate::ui::components::icon;
use crate::ui::panels::settings_shortcuts::ShortcutsSettingsSection;
use crate::ui::theme::ThemeMode;
use gtk::prelude::*;
use gtk::{
    Align, Box as GtkBox, Button, DropDown, GestureClick, Grid, Label, Orientation, PolicyType,
    ScrolledWindow, Stack, Switch, ToggleButton, gdk,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const TAB_WIDTH_LABELS: [&str; 3] = ["2 spaces", "4 spaces", "8 spaces"];
const PAGE_SIZE_LABELS: [&str; 5] = ["25 rows", "50 rows", "100 rows", "250 rows", "500 rows"];

fn card_box() -> GtkBox {
    let card = GtkBox::new(Orientation::Vertical, 10);
    card.add_css_class("settings-card");
    card
}

fn section_heading(icon_name: &str, text: &str) -> GtkBox {
    let row = GtkBox::new(Orientation::Horizontal, 8);
    row.set_valign(Align::Center);
    let img = icon::sized_image(icon_name, 16);
    let label = Label::new(Some(text));
    label.set_xalign(0.0);
    label.add_css_class("heading");
    row.append(&img);
    row.append(&label);
    row
}

fn button_content(icon_name: &str, text: &str) -> GtkBox {
    let row = GtkBox::new(Orientation::Horizontal, 6);
    row.set_valign(Align::Center);
    row.append(&icon::sized_image(icon_name, 14));
    row.append(&Label::new(Some(text)));
    row
}

fn setting_label(text: &str) -> Label {
    let title = Label::new(Some(text));
    title.set_xalign(0.0);
    title.set_hexpand(true);
    title.set_valign(Align::Center);
    title
}

fn toggle_row(title: &str) -> (GtkBox, Switch) {
    let row = GtkBox::new(Orientation::Horizontal, 16);
    row.set_valign(Align::Center);

    let switch = Switch::new();
    switch.add_css_class("view-switch");
    switch.set_valign(Align::Center);

    row.append(&setting_label(title));
    row.append(&switch);
    (row, switch)
}

#[derive(Clone)]
pub struct SettingsWorkspaceTab {
    pub tab_widget: GtkBox,
    pub page: ScrolledWindow,
    pages_stack: Stack,
    sync_fn: Rc<dyn Fn(&AppPreferences)>,
    prefs_state: Rc<RefCell<AppPreferences>>,
}

impl SettingsWorkspaceTab {
    pub fn sync(&self, prefs: &AppPreferences) {
        *self.prefs_state.borrow_mut() = prefs.clone();
        (self.sync_fn)(prefs);
    }

    pub fn show_section(&self, section: &str) {
        self.pages_stack.set_visible_child_name(section);
    }

    pub fn build(
        initial: AppPreferences,
        on_select_tab: impl Fn() + 'static,
        on_close_tab: impl Fn() + 'static,
        on_apply: impl Fn(&AppPreferences) + 'static,
    ) -> Self {
        let outer = GtkBox::new(Orientation::Vertical, 16);
        outer.set_halign(Align::Center);
        outer.set_width_request(560);
        outer.set_margin_start(28);
        outer.set_margin_end(28);
        outer.set_margin_top(24);
        outer.set_margin_bottom(28);

        // Header row
        let header_row = GtkBox::new(Orientation::Horizontal, 12);
        let page_title = Label::new(Some("Settings"));
        page_title.set_xalign(0.0);
        page_title.set_hexpand(true);
        page_title.set_valign(Align::Center);
        page_title.add_css_class("title-2");

        let reset_btn = Button::new();
        reset_btn.set_child(Some(&button_content("rotate-ccw", "Reset Defaults")));
        reset_btn.set_valign(Align::Center);

        header_row.append(&page_title);
        header_row.append(&reset_btn);
        outer.append(&header_row);

        let pages_stack = Stack::new();
        pages_stack.set_hexpand(true);

        let switcher_box = GtkBox::new(Orientation::Horizontal, 0);
        switcher_box.add_css_class("linked");
        switcher_box.set_halign(Align::Start);

        let general_btn = ToggleButton::new();
        general_btn.set_child(Some(&button_content("settings", "General")));
        general_btn.set_active(true);

        let shortcuts_btn = ToggleButton::new();
        shortcuts_btn.set_child(Some(&button_content("keyboard", "Shortcuts")));
        shortcuts_btn.set_group(Some(&general_btn));

        switcher_box.append(&general_btn);
        switcher_box.append(&shortcuts_btn);
        outer.append(&switcher_box);

        {
            let stack_for_gen = pages_stack.clone();
            general_btn.connect_toggled(move |btn| {
                if btn.is_active() {
                    stack_for_gen.set_visible_child_name("general");
                }
            });
            let stack_for_sc = pages_stack.clone();
            shortcuts_btn.connect_toggled(move |btn| {
                if btn.is_active() {
                    stack_for_sc.set_visible_child_name("shortcuts");
                }
            });
            let gen_sync = general_btn.clone();
            let sc_sync = shortcuts_btn.clone();
            pages_stack.connect_visible_child_name_notify(move |stack| {
                if stack.visible_child_name().as_deref() == Some("shortcuts") {
                    sc_sync.set_active(true);
                } else {
                    gen_sync.set_active(true);
                }
            });
        }

        let general_page = GtkBox::new(Orientation::Vertical, 16);

        // Appearance card
        let appearance_card = card_box();
        appearance_card.append(&section_heading("palette", "Appearance"));

        let appearance_row = GtkBox::new(Orientation::Horizontal, 16);
        appearance_row.set_valign(Align::Center);
        appearance_row.append(&setting_label("Color theme"));

        let theme_switcher = GtkBox::new(Orientation::Horizontal, 0);
        theme_switcher.add_css_class("linked");
        theme_switcher.set_valign(Align::Center);

        let light_btn = ToggleButton::new();
        light_btn.set_child(Some(&button_content("sun", "Light")));
        let dark_btn = ToggleButton::new();
        dark_btn.set_child(Some(&button_content("moon", "Dark")));
        dark_btn.set_group(Some(&light_btn));
        let system_btn = ToggleButton::new();
        system_btn.set_child(Some(&button_content("monitor", "System")));
        system_btn.set_group(Some(&light_btn));

        theme_switcher.append(&light_btn);
        theme_switcher.append(&dark_btn);
        theme_switcher.append(&system_btn);
        appearance_row.append(&theme_switcher);
        appearance_card.append(&appearance_row);
        general_page.append(&appearance_card);

        // SQL Editor card
        let editor_card = card_box();
        editor_card.append(&section_heading("code-2", "SQL Editor"));

        let editor_grid = Grid::new();
        editor_grid.set_row_spacing(10);
        editor_grid.set_column_spacing(16);

        let font_controls = GtkBox::new(Orientation::Horizontal, 2);
        font_controls.set_valign(Align::Center);
        font_controls.set_halign(Align::End);

        let font_dec_btn = Button::with_label("-");
        font_dec_btn.add_css_class("view-zoom-btn");
        font_dec_btn.set_tooltip_text(Some("Decrease font size"));

        let font_reset_btn = Button::with_label(&format!("{DEFAULT_EDITOR_FONT_SIZE}pt"));
        font_reset_btn.add_css_class("flat");
        font_reset_btn.add_css_class("view-zoom-value");
        font_reset_btn.set_tooltip_text(Some("Reset font size to default"));

        let font_inc_btn = Button::with_label("+");
        font_inc_btn.add_css_class("view-zoom-btn");
        font_inc_btn.set_tooltip_text(Some("Increase font size"));

        font_controls.append(&font_dec_btn);
        font_controls.append(&font_reset_btn);
        font_controls.append(&font_inc_btn);

        let tab_dropdown = DropDown::from_strings(&TAB_WIDTH_LABELS);
        tab_dropdown.set_valign(Align::Center);

        editor_grid.attach(&setting_label("Font size"), 0, 0, 1, 1);
        editor_grid.attach(&font_controls, 1, 0, 1, 1);
        editor_grid.attach(&setting_label("Indentation width"), 0, 1, 1, 1);
        editor_grid.attach(&tab_dropdown, 1, 1, 1, 1);
        editor_card.append(&editor_grid);

        let (spaces_row, spaces_switch) = toggle_row("Insert spaces instead of tabs");
        let (line_numbers_row, line_numbers_switch) = toggle_row("Show line numbers");
        let (current_line_row, current_line_switch) = toggle_row("Highlight current line");
        let (auto_indent_row, auto_indent_switch) = toggle_row("Auto-indent new lines");
        let (toolbar_row, toolbar_switch) = toggle_row("Show floating editor action toolbar");
        editor_card.append(&spaces_row);
        editor_card.append(&line_numbers_row);
        editor_card.append(&current_line_row);
        editor_card.append(&auto_indent_row);
        editor_card.append(&toolbar_row);
        general_page.append(&editor_card);

        // Data Browser & Workspace card
        let workspace_card = card_box();
        workspace_card.append(&section_heading("table", "Data Browser & Workspace"));

        let browser_grid = Grid::new();
        browser_grid.set_row_spacing(10);
        browser_grid.set_column_spacing(16);

        let page_size_dropdown = DropDown::from_strings(&PAGE_SIZE_LABELS);
        page_size_dropdown.set_valign(Align::Center);
        browser_grid.attach(&setting_label("Rows per page"), 0, 0, 1, 1);
        browser_grid.attach(&page_size_dropdown, 1, 0, 1, 1);
        workspace_card.append(&browser_grid);

        let (restore_row, restore_switch) =
            toggle_row("Reopen last database workspace on startup");
        workspace_card.append(&restore_row);
        general_page.append(&workspace_card);

        pages_stack.add_titled(&general_page, Some("general"), "General");

        let prefs_state = Rc::new(RefCell::new(initial.clone()));
        let suppress_sync = Rc::new(Cell::new(false));
        let on_apply = Rc::new(on_apply);

        let emit_change = {
            let suppress_sync = suppress_sync.clone();
            let prefs_state = prefs_state.clone();
            let on_apply = on_apply.clone();
            Rc::new(move |update: Box<dyn FnOnce(&mut AppPreferences)>| {
                if suppress_sync.get() {
                    return;
                }
                let mut prefs = prefs_state.borrow_mut();
                update(&mut prefs);
                on_apply(&prefs);
            })
        };

        let shortcuts_section =
            ShortcutsSettingsSection::build(prefs_state.clone(), emit_change.clone());
        pages_stack.add_titled(&shortcuts_section.root, Some("shortcuts"), "Shortcuts");
        outer.append(&pages_stack);

        let page = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Automatic)
            .vscrollbar_policy(PolicyType::Automatic)
            .hexpand(true)
            .vexpand(true)
            .child(&outer)
            .build();

        // Tab widget for workspace tab bar
        let tab_widget = GtkBox::new(Orientation::Horizontal, 6);
        tab_widget.add_css_class("editor-tab");
        tab_widget.set_valign(Align::Center);

        let tab_icon = icon::sized_image("settings", 13);
        tab_icon.set_valign(Align::Center);
        let tab_label = Label::new(Some("Settings"));
        let close_button = Button::new();
        close_button.set_child(Some(&icon::sized_image("x", 12)));
        close_button.set_tooltip_text(Some("Close settings"));
        close_button.add_css_class("flat");
        close_button.add_css_class("tab-close-button");

        tab_widget.append(&tab_icon);
        tab_widget.append(&tab_label);
        tab_widget.append(&close_button);

        {
            let click = GestureClick::builder().button(0).build();
            let on_select = Rc::new(on_select_tab);
            let on_close_mid = Rc::new(on_close_tab);
            let on_close_btn = on_close_mid.clone();

            click.connect_pressed(move |gesture, _, _, _| {
                if gesture.current_button() == gdk::BUTTON_PRIMARY {
                    on_select();
                } else if gesture.current_button() == gdk::BUTTON_MIDDLE {
                    on_close_mid();
                }
            });
            tab_widget.add_controller(click);

            close_button.connect_clicked(move |_| {
                on_close_btn();
            });
        }

        let sync_font_stepper = {
            let font_dec_btn = font_dec_btn.clone();
            let font_reset_btn = font_reset_btn.clone();
            let font_inc_btn = font_inc_btn.clone();
            Rc::new(move |size: u32| {
                font_reset_btn.set_label(&format!("{size}pt"));
                font_dec_btn.set_sensitive(size > MIN_EDITOR_FONT_SIZE);
                font_inc_btn.set_sensitive(size < MAX_EDITOR_FONT_SIZE);
            })
        };

        let sync_controls: Rc<dyn Fn(&AppPreferences)> = {
            let suppress_sync = suppress_sync.clone();
            let light_btn = light_btn.clone();
            let dark_btn = dark_btn.clone();
            let system_btn = system_btn.clone();
            let sync_font_stepper = sync_font_stepper.clone();
            let tab_dropdown = tab_dropdown.clone();
            let spaces_switch = spaces_switch.clone();
            let line_numbers_switch = line_numbers_switch.clone();
            let current_line_switch = current_line_switch.clone();
            let auto_indent_switch = auto_indent_switch.clone();
            let toolbar_switch = toolbar_switch.clone();
            let page_size_dropdown = page_size_dropdown.clone();
            let restore_switch = restore_switch.clone();

            Rc::new(move |prefs: &AppPreferences| {
                suppress_sync.set(true);
                match prefs.theme {
                    ThemeMode::Light => light_btn.set_active(true),
                    ThemeMode::Dark => dark_btn.set_active(true),
                    ThemeMode::System => system_btn.set_active(true),
                }
                sync_font_stepper(prefs.editor_font_size);
                let tab_idx = ALLOWED_TAB_WIDTHS
                    .iter()
                    .position(|&w| w == prefs.tab_width)
                    .unwrap_or(1) as u32;
                tab_dropdown.set_selected(tab_idx);
                spaces_switch.set_active(prefs.insert_spaces);
                line_numbers_switch.set_active(prefs.show_line_numbers);
                current_line_switch.set_active(prefs.highlight_current_line);
                auto_indent_switch.set_active(prefs.auto_indent);
                toolbar_switch.set_active(prefs.show_editor_toolbar);
                let page_idx = ALLOWED_PAGE_SIZES
                    .iter()
                    .position(|&s| s == prefs.browse_page_size)
                    .unwrap_or(2) as u32;
                page_size_dropdown.set_selected(page_idx);
                restore_switch.set_active(prefs.restore_last_workspace);
                shortcuts_section.sync(prefs);
                suppress_sync.set(false);
            })
        };

        sync_controls(&initial);

        for (btn, mode) in [
            (&light_btn, ThemeMode::Light),
            (&dark_btn, ThemeMode::Dark),
            (&system_btn, ThemeMode::System),
        ] {
            let emit = emit_change.clone();
            btn.connect_toggled(move |tb| {
                if tb.is_active() {
                    emit(Box::new(move |p| p.theme = mode));
                }
            });
        }
        let apply_font_size = {
            let emit = emit_change.clone();
            let sync_font_stepper = sync_font_stepper.clone();
            Rc::new(move |target: u32| {
                let size = target.clamp(MIN_EDITOR_FONT_SIZE, MAX_EDITOR_FONT_SIZE);
                sync_font_stepper(size);
                emit(Box::new(move |p| p.editor_font_size = size));
            })
        };
        {
            let prefs_state = prefs_state.clone();
            let apply_font_size = apply_font_size.clone();
            font_dec_btn.connect_clicked(move |_| {
                let current = prefs_state.borrow().editor_font_size;
                apply_font_size(current.saturating_sub(1));
            });
        }
        {
            let apply_font_size = apply_font_size.clone();
            font_reset_btn.connect_clicked(move |_| {
                apply_font_size(DEFAULT_EDITOR_FONT_SIZE);
            });
        }
        {
            let prefs_state = prefs_state.clone();
            let apply_font_size = apply_font_size.clone();
            font_inc_btn.connect_clicked(move |_| {
                let current = prefs_state.borrow().editor_font_size;
                apply_font_size(current.saturating_add(1));
            });
        }
        {
            let emit = emit_change.clone();
            tab_dropdown.connect_selected_notify(move |dd| {
                let width = ALLOWED_TAB_WIDTHS
                    .get(dd.selected() as usize)
                    .copied()
                    .unwrap_or(4);
                emit(Box::new(move |p| p.tab_width = width));
            });
        }

        let connect_switch = |sw: &Switch, setter: fn(&mut AppPreferences, bool)| {
            let emit = emit_change.clone();
            sw.connect_active_notify(move |s| {
                let active = s.is_active();
                emit(Box::new(move |p| setter(p, active)));
            });
        };
        connect_switch(&spaces_switch, |p, v| p.insert_spaces = v);
        connect_switch(&line_numbers_switch, |p, v| p.show_line_numbers = v);
        connect_switch(&current_line_switch, |p, v| p.highlight_current_line = v);
        connect_switch(&auto_indent_switch, |p, v| p.auto_indent = v);
        connect_switch(&toolbar_switch, |p, v| p.show_editor_toolbar = v);
        {
            let emit = emit_change.clone();
            page_size_dropdown.connect_selected_notify(move |dd| {
                let size = ALLOWED_PAGE_SIZES
                    .get(dd.selected() as usize)
                    .copied()
                    .unwrap_or(100);
                emit(Box::new(move |p| p.browse_page_size = size));
            });
        }
        connect_switch(&restore_switch, |p, v| p.restore_last_workspace = v);

        {
            let prefs_state = prefs_state.clone();
            let sync_controls = sync_controls.clone();
            let on_apply = on_apply.clone();
            reset_btn.connect_clicked(move |_| {
                let defaults = AppPreferences::default();
                *prefs_state.borrow_mut() = defaults.clone();
                sync_controls(&defaults);
                on_apply(&defaults);
            });
        }

        Self {
            tab_widget,
            page,
            pages_stack,
            sync_fn: sync_controls,
            prefs_state,
        }
    }
}

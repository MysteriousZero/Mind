use super::settings_cards::{build_general_cards, button_content};
use super::settings_general::{GeneralWireCtx, PrefsEmitFn, wire_general_signals};
use crate::app::preferences::AppPreferences;
use crate::ui::components::icon;
use crate::ui::panels::settings_shortcuts::ShortcutsSettingsSection;
use crate::ui::panels::settings_theme::AppearanceSettingsSection;
use crate::ui::theme::{ThemeManager, ThemeSnapshot};
use gtk::prelude::*;
use gtk::{
    Align, Box as GtkBox, Button, GestureClick, Label, Orientation, PolicyType, ScrolledWindow,
    Stack, ToggleButton, gdk,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub(super) type SettingsSyncFn = Rc<dyn Fn(&AppPreferences, Option<&ThemeSnapshot>)>;
pub(super) type PrefsApplyFn = Rc<dyn Fn(&AppPreferences)>;

#[derive(Clone)]
pub struct SettingsWorkspaceTab {
    pub tab_widget: GtkBox,
    pub page: ScrolledWindow,
    pages_stack: Stack,
    sync_fn: SettingsSyncFn,
    prefs_state: Rc<RefCell<AppPreferences>>,
    appearance: AppearanceSettingsSection,
}

impl SettingsWorkspaceTab {
    pub fn sync(&self, prefs: &AppPreferences, snapshot: Option<&ThemeSnapshot>) {
        *self.prefs_state.borrow_mut() = prefs.clone();
        (self.sync_fn)(prefs, snapshot);
    }

    pub fn cancel_theme_preview(&self) {
        self.appearance.cancel_preview();
    }

    pub fn show_section(&self, section: &str) {
        self.pages_stack.set_visible_child_name(section);
    }

    pub fn build(
        initial: AppPreferences,
        theme_mgr: Rc<RefCell<ThemeManager>>,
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

        let prefs_state = Rc::new(RefCell::new(initial.clone()));
        let suppress_sync = Rc::new(Cell::new(false));
        let on_apply: PrefsApplyFn = Rc::new(on_apply);

        let emit_change: PrefsEmitFn = {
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

        let appearance = {
            let emit = emit_change.clone();
            AppearanceSettingsSection::build(&initial, theme_mgr.clone(), &outer, move |id| {
                emit(Box::new(move |p| p.theme_id = id));
            })
        };
        general_page.append(&appearance.root);

        let controls = build_general_cards(&general_page, reset_btn);
        pages_stack.add_titled(&general_page, Some("general"), "General");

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
        let sync_controls = wire_general_signals(
            &controls,
            GeneralWireCtx {
                initial: &initial,
                prefs_state: &prefs_state,
                suppress_sync: &suppress_sync,
                emit_change: &emit_change,
                on_apply: &on_apply,
                theme_mgr: &theme_mgr,
                appearance: &appearance,
                shortcuts_section: &shortcuts_section,
            },
        );
        Self {
            tab_widget,
            page,
            pages_stack,
            sync_fn: sync_controls,
            prefs_state,
            appearance,
        }
    }
}

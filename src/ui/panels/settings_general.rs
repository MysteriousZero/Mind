use super::settings::{PrefsApplyFn, SettingsSyncFn};
use super::settings_shortcuts::ShortcutsSettingsSection;
use super::settings_theme::AppearanceSettingsSection;
use crate::app::preferences::{
    ALLOWED_PAGE_SIZES, ALLOWED_TAB_WIDTHS, AppPreferences, DEFAULT_EDITOR_FONT_SIZE,
    DEFAULT_THEME_ID, MAX_EDITOR_FONT_SIZE, MIN_EDITOR_FONT_SIZE,
};
use crate::ui::theme::{ThemeManager, ThemeSnapshot};
use gtk::prelude::*;
use gtk::{Button, DropDown, Switch};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub(super) type PrefsEmitFn = Rc<dyn Fn(Box<dyn FnOnce(&mut AppPreferences)>)>;

pub(super) struct GeneralControls {
    pub font_dec_btn: Button,
    pub font_reset_btn: Button,
    pub font_inc_btn: Button,
    pub tab_dropdown: DropDown,
    pub spaces_switch: Switch,
    pub line_numbers_switch: Switch,
    pub current_line_switch: Switch,
    pub auto_indent_switch: Switch,
    pub toolbar_switch: Switch,
    pub page_size_dropdown: DropDown,
    pub restore_switch: Switch,
    pub reset_btn: Button,
}

pub(super) struct GeneralWireCtx<'a> {
    pub initial: &'a AppPreferences,
    pub prefs_state: &'a Rc<RefCell<AppPreferences>>,
    pub suppress_sync: &'a Rc<Cell<bool>>,
    pub emit_change: &'a PrefsEmitFn,
    pub on_apply: &'a PrefsApplyFn,
    pub theme_mgr: &'a Rc<RefCell<ThemeManager>>,
    pub appearance: &'a AppearanceSettingsSection,
    pub shortcuts_section: &'a ShortcutsSettingsSection,
}

pub(super) fn wire_general_signals(c: &GeneralControls, ctx: GeneralWireCtx<'_>) -> SettingsSyncFn {
    let initial = ctx.initial;
    let prefs_state = ctx.prefs_state;
    let suppress_sync = ctx.suppress_sync;
    let emit_change = ctx.emit_change;
    let on_apply = ctx.on_apply;
    let theme_mgr = ctx.theme_mgr;
    let appearance = ctx.appearance;
    let shortcuts_section = ctx.shortcuts_section.clone();
    let font_dec_btn = &c.font_dec_btn;
    let font_reset_btn = &c.font_reset_btn;
    let font_inc_btn = &c.font_inc_btn;
    let tab_dropdown = &c.tab_dropdown;
    let spaces_switch = &c.spaces_switch;
    let line_numbers_switch = &c.line_numbers_switch;
    let current_line_switch = &c.current_line_switch;
    let auto_indent_switch = &c.auto_indent_switch;
    let toolbar_switch = &c.toolbar_switch;
    let page_size_dropdown = &c.page_size_dropdown;
    let restore_switch = &c.restore_switch;
    let reset_btn = &c.reset_btn;
    let shortcuts_section = shortcuts_section.clone();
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

    let sync_controls: SettingsSyncFn = {
        let suppress_sync = suppress_sync.clone();
        let sync_font_stepper = sync_font_stepper.clone();
        let appearance = appearance.clone();
        let tab_dropdown = tab_dropdown.clone();
        let spaces_switch = spaces_switch.clone();
        let line_numbers_switch = line_numbers_switch.clone();
        let current_line_switch = current_line_switch.clone();
        let auto_indent_switch = auto_indent_switch.clone();
        let toolbar_switch = toolbar_switch.clone();
        let page_size_dropdown = page_size_dropdown.clone();
        let restore_switch = restore_switch.clone();

        Rc::new(
            move |prefs: &AppPreferences, snapshot: Option<&ThemeSnapshot>| {
                suppress_sync.set(true);
                appearance.sync(prefs, snapshot);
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
            },
        )
    };

    sync_controls(initial, None);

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
    connect_switch(spaces_switch, |p, v| p.insert_spaces = v);
    connect_switch(line_numbers_switch, |p, v| p.show_line_numbers = v);
    connect_switch(current_line_switch, |p, v| p.highlight_current_line = v);
    connect_switch(auto_indent_switch, |p, v| p.auto_indent = v);
    connect_switch(toolbar_switch, |p, v| p.show_editor_toolbar = v);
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
    connect_switch(restore_switch, |p, v| p.restore_last_workspace = v);

    {
        let prefs_state = prefs_state.clone();
        let theme_mgr = theme_mgr.clone();
        let appearance = appearance.clone();
        let sync_controls = sync_controls.clone();
        let on_apply = on_apply.clone();
        reset_btn.connect_clicked(move |_| {
            appearance.cancel_preview();
            theme_mgr.borrow_mut().set_active_theme(DEFAULT_THEME_ID);
            let defaults = AppPreferences::default();
            *prefs_state.borrow_mut() = defaults.clone();
            let snap = theme_mgr.borrow().snapshot();
            sync_controls(&defaults, Some(&snap));
            on_apply(&defaults);
        });
    }
    sync_controls
}

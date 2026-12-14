use super::EditorPanel;
use crate::app::preferences::AppPreferences;
use crate::ui::components::erd::ErdWorkspaceTab;
use crate::ui::panels::settings::SettingsWorkspaceTab;
use crate::ui::theme::{ThemeManager, ThemeSnapshot};
use gtk::prelude::*;
use gtk::{Box as GtkBox, Widget};
use std::cell::RefCell;
use std::rc::Rc;

impl EditorPanel {
    fn activate_auxiliary_tab(&self, tab_widget: &GtkBox, page: &impl IsA<Widget>) {
        for tab in self.tabs.borrow().iter() {
            tab.completion_popup.hide();
            tab.tab_widget.remove_css_class("active");
        }
        if let Some(erd) = self.erd_tab.borrow().as_ref() {
            erd.tab_widget.remove_css_class("active");
        }
        if let Some(settings) = self.settings_tab.borrow().as_ref() {
            settings.tab_widget.remove_css_class("active");
        }
        tab_widget.add_css_class("active");
        self.action_bar.set_visible(false);
        self.find_bar.close_bar();
        self.find_bar.set_target(None);
        self.pages_stack.set_visible_child(page);
        self.ensure_tab_visible(tab_widget);
        if let Some(callback) = self.on_cursor_diagnostic.borrow().as_ref() {
            callback(None);
        }
    }

    pub fn open_erd_tab(&self) {
        if let Some(existing) = self.erd_tab.borrow().clone() {
            self.select_erd_tab(&existing);
            return;
        }

        let schema_borrow = self.schema.borrow();
        let panel_select = self.clone();
        let panel_close = self.clone();
        let on_select_cb = self.on_erd_select_table.clone();
        let on_open_cb = self.on_erd_open_table.clone();

        let erd = ErdWorkspaceTab::build(
            schema_borrow.as_ref(),
            move || {
                if let Some(tab) = panel_select.erd_tab.borrow().clone() {
                    panel_select.select_erd_tab(&tab);
                }
            },
            move || panel_close.close_erd_tab(),
            move |tbl| {
                if let Some(cb) = on_select_cb.borrow().as_ref() {
                    cb(tbl.map(str::to_string));
                }
            },
            move |tbl| {
                if let Some(cb) = on_open_cb.borrow().as_ref() {
                    cb(tbl);
                }
            },
        );
        drop(schema_borrow);

        self.tabs_strip.append(&erd.tab_widget);
        self.pages_stack.add_child(&erd.page);
        *self.erd_tab.borrow_mut() = Some(erd.clone());
        self.sync_visibility();
        self.select_erd_tab(&erd);
    }

    pub(super) fn select_erd_tab(&self, erd: &ErdWorkspaceTab) {
        self.activate_auxiliary_tab(&erd.tab_widget, &erd.page);
    }

    pub(super) fn close_erd_tab(&self) {
        let Some(erd) = self.erd_tab.borrow_mut().take() else {
            return;
        };
        let was_active = self
            .pages_stack
            .visible_child()
            .is_some_and(|active| &active == erd.page.upcast_ref::<Widget>());

        self.tabs_strip.remove(&erd.tab_widget);
        self.pages_stack.remove(&erd.page);

        if was_active {
            let next_page = self.tabs.borrow().last().map(|t| t.page.clone());
            if let Some(next) = next_page {
                self.select_page(&next);
            }
        }
        self.sync_visibility();
    }

    pub fn open_settings_tab_section(
        &self,
        initial: AppPreferences,
        theme_mgr: Rc<RefCell<ThemeManager>>,
        section: Option<&str>,
        on_apply: impl Fn(&AppPreferences) + 'static,
    ) {
        if let Some(existing) = self.settings_tab.borrow().clone() {
            let snapshot = theme_mgr.borrow().snapshot();
            existing.sync(&initial, Some(&snapshot));
            if let Some(sec) = section {
                existing.show_section(sec);
            }
            self.select_settings_tab(&existing);
            return;
        }

        let panel_select = self.clone();
        let panel_close = self.clone();
        let settings = SettingsWorkspaceTab::build(
            initial,
            theme_mgr,
            move || {
                if let Some(tab) = panel_select.settings_tab.borrow().clone() {
                    panel_select.select_settings_tab(&tab);
                }
            },
            move || panel_close.close_settings_tab(),
            on_apply,
        );
        if let Some(sec) = section {
            settings.show_section(sec);
        }

        self.tabs_strip.append(&settings.tab_widget);
        self.pages_stack.add_child(&settings.page);
        *self.settings_tab.borrow_mut() = Some(settings.clone());
        self.sync_visibility();
        self.select_settings_tab(&settings);
    }

    pub fn sync_settings_preferences(
        &self,
        prefs: &AppPreferences,
        snapshot: Option<&ThemeSnapshot>,
    ) {
        if let Some(settings) = self.settings_tab.borrow().as_ref() {
            settings.sync(prefs, snapshot);
        }
    }

    fn select_settings_tab(&self, settings: &SettingsWorkspaceTab) {
        self.activate_auxiliary_tab(&settings.tab_widget, &settings.page);
    }

    pub(super) fn close_settings_tab(&self) {
        let Some(settings) = self.settings_tab.borrow_mut().take() else {
            return;
        };
        settings.cancel_theme_preview();
        let was_active = self
            .pages_stack
            .visible_child()
            .is_some_and(|active| &active == settings.page.upcast_ref::<Widget>());

        self.tabs_strip.remove(&settings.tab_widget);
        self.pages_stack.remove(&settings.page);

        if was_active {
            let next_page = self.tabs.borrow().last().map(|t| t.page.clone());
            if let Some(next) = next_page {
                self.select_page(&next);
            } else if let Some(erd) = self.erd_tab.borrow().clone() {
                self.select_erd_tab(&erd);
            }
        }
        self.sync_visibility();
    }
}

mod builder_signals;
mod builder_state;
mod helpers;
mod overview_list;
mod overview_signals;
mod widgets;

use crate::app::preferences::AppPreferences;
use crate::ui::components::icon;
use crate::ui::theme::{ThemeManager, ThemeSnapshot};
use gtk::prelude::*;
use gtk::{Align, Box as GtkBox, Label, Orientation, Stack, Widget};
use helpers::AppearanceSyncFn;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone)]
pub struct AppearanceSettingsSection {
    pub root: GtkBox,
    sync_fn: AppearanceSyncFn,
    cancel_preview_fn: Rc<dyn Fn()>,
}

impl AppearanceSettingsSection {
    pub fn sync(&self, prefs: &AppPreferences, snapshot: Option<&ThemeSnapshot>) {
        (self.sync_fn)(prefs, snapshot);
    }

    pub fn cancel_preview(&self) {
        (self.cancel_preview_fn)();
    }

    pub fn build(
        initial_prefs: &AppPreferences,
        theme_mgr: Rc<RefCell<ThemeManager>>,
        page_anchor: &impl IsA<Widget>,
        emit_theme_id: impl Fn(String) + 'static,
    ) -> Self {
        let emit_theme_id: Rc<dyn Fn(String)> = Rc::new(emit_theme_id);

        let root = GtkBox::new(Orientation::Vertical, 10);
        root.add_css_class("settings-card");

        let heading_row = GtkBox::new(Orientation::Horizontal, 8);
        heading_row.set_valign(Align::Center);
        let img = icon::sized_image("palette", 16);
        let heading = Label::new(Some("Appearance"));
        heading.set_xalign(0.0);
        heading.add_css_class("heading");
        heading_row.append(&img);
        heading_row.append(&heading);
        root.append(&heading_row);

        let stack = Stack::new();
        stack.set_hexpand(true);
        stack.set_vhomogeneous(false);
        root.append(&stack);

        let overview_widgets = widgets::build_overview_page(&stack);
        let builder_widgets = widgets::build_builder_page(&stack);
        stack.set_visible_child_name("overview");

        let snapshot_init = theme_mgr.borrow().snapshot();
        let state =
            builder_state::build_state(&snapshot_init, &theme_mgr, &stack, &builder_widgets);
        builder_signals::connect_builder_signals(&builder_widgets, &state, &theme_mgr);
        let cancel_preview_fn: Rc<dyn Fn()> = {
            let in_builder = state.in_builder.clone();
            let stack = stack.clone();
            let theme_mgr = theme_mgr.clone();
            Rc::new(move || {
                if in_builder.get() {
                    in_builder.set(false);
                    stack.set_visible_child_name("overview");
                    theme_mgr.borrow_mut().set_preview(None);
                }
            })
        };
        {
            let cancel = cancel_preview_fn.clone();
            builder_widgets
                .cancel_builder_btn
                .connect_clicked(move |_| {
                    cancel();
                });
        }
        {
            let in_builder = state.in_builder.clone();
            let stack = stack.clone();
            let draft_theme = state.draft_theme.clone();
            let name_entry = builder_widgets.name_entry.clone();
            let builder_feedback = builder_widgets.builder_feedback.clone();
            let theme_mgr = theme_mgr.clone();
            let emit_theme_id = emit_theme_id.clone();

            builder_widgets.save_builder_btn.connect_clicked(move |_| {
                let mut draft = draft_theme.borrow().clone();
                draft.name = name_entry.text().trim().to_string();
                let theme_id = draft.id.clone();
                if let Err(err) = theme_mgr.borrow_mut().upsert_theme(draft, true) {
                    builder_feedback.remove_css_class("plan-badge-warn");
                    builder_feedback.add_css_class("error-label");
                    builder_feedback.set_text(&err);
                    builder_feedback.set_visible(true);
                    return;
                }
                in_builder.set(false);
                stack.set_visible_child_name("overview");
                emit_theme_id(theme_id);
            });
        }
        let rebuild_themes_list = overview_list::build_rebuild_themes_list(
            &overview_widgets,
            &state,
            &theme_mgr,
            page_anchor.as_ref(),
            &emit_theme_id,
        );
        let sync_fn = overview_signals::connect_overview_signals(
            &overview_widgets,
            &state,
            &theme_mgr,
            page_anchor.as_ref(),
            &emit_theme_id,
            rebuild_themes_list,
        );

        sync_fn(initial_prefs, Some(&snapshot_init));

        Self {
            root,
            sync_fn,
            cancel_preview_fn,
        }
    }
}

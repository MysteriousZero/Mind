use super::builder_state::ThemeUiState;
use super::helpers::{slugify_filename, swatch_strip, theme_file_dialog};
use super::widgets::OverviewWidgets;
use crate::ui::components::icon;
use crate::ui::theme::{ThemeManager, ThemeVariantKind};
use gtk::gio;
use gtk::prelude::*;
use gtk::{Align, Box as GtkBox, Button, GestureClick, Label, Orientation, Widget, Window};
use std::cell::RefCell;
use std::fs;
use std::rc::Rc;

pub(super) fn build_rebuild_themes_list(
    o: &OverviewWidgets,
    s: &ThemeUiState,
    theme_mgr: &Rc<RefCell<ThemeManager>>,
    page_anchor: &Widget,
    emit_theme_id: &Rc<dyn Fn(String)>,
) -> Rc<dyn Fn()> {
    let themes_list_box = o.themes_list_box.clone();
    let overview_feedback = o.overview_feedback.clone();
    let themes_cache = s.themes_cache.clone();
    let active_id_state = s.active_id_state.clone();
    let open_builder = s.open_builder.clone();
    let theme_mgr = theme_mgr.clone();
    let emit_theme_id = emit_theme_id.clone();
    let rebuild_themes_list: Rc<dyn Fn()> = {
        let themes_list_box = themes_list_box.clone();
        let themes_cache = themes_cache.clone();
        let active_id_state = active_id_state.clone();
        let theme_mgr = theme_mgr.clone();
        let open_builder = open_builder.clone();
        let emit_theme_id = emit_theme_id.clone();
        let overview_feedback = overview_feedback.clone();
        let page_anchor = page_anchor.clone();

        Rc::new(move || {
            while let Some(child) = themes_list_box.first_child() {
                themes_list_box.remove(&child);
            }
            let themes = themes_cache.borrow().clone();
            let active_id = active_id_state.borrow().clone();

            if themes.is_empty() {
                let empty_hint = Label::new(Some(
                    "No custom themes created yet. Click Create Theme to pick colors for Mind's CSS variables.",
                ));
                empty_hint.set_xalign(0.0);
                empty_hint.set_wrap(true);
                empty_hint.add_css_class("dim-label");
                empty_hint.add_css_class("caption");
                themes_list_box.append(&empty_hint);
                return;
            }

            for theme in themes {
                let row = GtkBox::new(Orientation::Horizontal, 8);
                row.add_css_class("plan-row");
                row.set_valign(Align::Center);

                row.append(&swatch_strip(&theme));

                let text_col = GtkBox::new(Orientation::Vertical, 1);
                text_col.set_hexpand(true);
                text_col.set_valign(Align::Center);

                let name_lbl = Label::new(Some(&theme.name));
                name_lbl.set_xalign(0.0);
                let meta_str = match theme.variant_kind {
                    ThemeVariantKind::Both => "Light & Dark".to_string(),
                    ThemeVariantKind::Single if theme.single_dark => {
                        "Single variant · Dark".to_string()
                    }
                    ThemeVariantKind::Single => "Single variant · Light".to_string(),
                };
                let meta_lbl = Label::new(Some(&meta_str));
                meta_lbl.set_xalign(0.0);
                meta_lbl.add_css_class("dim-label");
                meta_lbl.add_css_class("caption");
                text_col.append(&name_lbl);
                text_col.append(&meta_lbl);
                row.append(&text_col);

                // Click row title to activate that theme
                {
                    let click = GestureClick::new();
                    let tid = theme.id.clone();
                    let theme_mgr = theme_mgr.clone();
                    let emit_theme_id = emit_theme_id.clone();
                    click.connect_pressed(move |_, _, _, _| {
                        let resolved = theme_mgr.borrow_mut().set_active_theme(&tid);
                        emit_theme_id(resolved);
                    });
                    text_col.add_controller(click);
                }

                if theme.id == active_id {
                    let badge = Label::new(Some("Active"));
                    badge.add_css_class("plan-badge");
                    badge.add_css_class("plan-badge-ok");
                    badge.set_valign(Align::Center);
                    row.append(&badge);
                }

                let edit_btn = Button::new();
                edit_btn.set_child(Some(&icon::sized_image("pencil", 13)));
                edit_btn.add_css_class("flat");
                edit_btn.set_tooltip_text(Some("Edit theme"));
                {
                    let open_builder = open_builder.clone();
                    let t = theme.clone();
                    edit_btn.connect_clicked(move |_| {
                        open_builder(t.clone(), "Edit Theme");
                    });
                }

                let dup_btn = Button::new();
                dup_btn.set_child(Some(&icon::sized_image("copy", 13)));
                dup_btn.add_css_class("flat");
                dup_btn.set_tooltip_text(Some("Duplicate theme"));
                {
                    let theme_mgr = theme_mgr.clone();
                    let open_builder = open_builder.clone();
                    let tid = theme.id.clone();
                    dup_btn.connect_clicked(move |_| {
                        let copy = theme_mgr.borrow_mut().duplicate_theme(Some(&tid));
                        open_builder(copy, "Create Theme");
                    });
                }

                let export_btn = Button::new();
                export_btn.set_child(Some(&icon::sized_image("download", 13)));
                export_btn.add_css_class("flat");
                export_btn.set_tooltip_text(Some("Export theme as TOML"));
                {
                    let t = theme.clone();
                    let page_anchor = page_anchor.clone();
                    let feedback = overview_feedback.clone();
                    export_btn.connect_clicked(move |_| {
                        let dialog = theme_file_dialog("Export Theme", "Export");
                        dialog.set_initial_name(Some(&slugify_filename(&t.name)));
                        let parent = page_anchor.root().and_downcast::<Window>();
                        let t = t.clone();
                        let feedback = feedback.clone();
                        dialog.save(
                            parent.as_ref(),
                            None::<&gio::Cancellable>,
                            move |res| match res {
                                Ok(file) => {
                                    let Some(path) = file.path() else {
                                        return;
                                    };
                                    match t.to_toml_string() {
                                        Ok(body) => {
                                            if let Err(err) = fs::write(&path, body) {
                                                feedback.add_css_class("error-label");
                                                feedback.set_text(&format!(
                                                    "Failed to write {}: {err}",
                                                    path.display()
                                                ));
                                                feedback.set_visible(true);
                                            } else {
                                                feedback.set_visible(false);
                                            }
                                        }
                                        Err(err) => {
                                            feedback.add_css_class("error-label");
                                            feedback.set_text(&err);
                                            feedback.set_visible(true);
                                        }
                                    }
                                }
                                Err(err) if !crate::ui::dialogs::is_dialog_cancelled(&err) => {
                                    feedback.add_css_class("error-label");
                                    feedback.set_text(&format!("Export failed: {err}"));
                                    feedback.set_visible(true);
                                }
                                Err(_) => {}
                            },
                        );
                    });
                }

                let delete_btn = Button::new();
                delete_btn.set_child(Some(&icon::sized_image("trash-2", 13)));
                delete_btn.add_css_class("flat");
                delete_btn.set_tooltip_text(Some("Delete theme"));
                {
                    let tid = theme.id.clone();
                    let theme_mgr = theme_mgr.clone();
                    let emit_theme_id = emit_theme_id.clone();
                    let feedback = overview_feedback.clone();
                    delete_btn.connect_clicked(move |_| {
                        if let Err(err) = theme_mgr.borrow_mut().delete_theme(&tid) {
                            feedback.add_css_class("error-label");
                            feedback.set_text(&err);
                            feedback.set_visible(true);
                            return;
                        }
                        feedback.set_visible(false);
                        let next_id = theme_mgr.borrow().active_theme_id().to_string();
                        emit_theme_id(next_id);
                    });
                }

                row.append(&edit_btn);
                row.append(&dup_btn);
                row.append(&export_btn);
                row.append(&delete_btn);
                themes_list_box.append(&row);
            }
        })
    };
    rebuild_themes_list
}

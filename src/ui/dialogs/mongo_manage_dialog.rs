use gtk::prelude::*;
use gtk::{
    AlertDialog, ApplicationWindow, Box as GtkBox, Button, CheckButton, Entry, Grid, Label,
    Orientation, Window,
};
use std::rc::Rc;

pub fn show_mongo_manage_dialog(parent: &ApplicationWindow, on_execute: impl Fn(String) + 'static) {
    let dialog = Window::builder()
        .title("MongoDB Collections & Indexes")
        .transient_for(parent)
        .modal(true)
        .default_width(500)
        .resizable(false)
        .build();

    let outer = GtkBox::new(Orientation::Vertical, 12);
    outer.set_margin_start(16);
    outer.set_margin_end(16);
    outer.set_margin_top(14);
    outer.set_margin_bottom(14);

    let on_exec = Rc::new(on_execute);

    // 1. Create Collection
    let create_grid = Grid::new();
    create_grid.set_row_spacing(6);
    create_grid.set_column_spacing(8);
    let create_name = Entry::new();
    create_name.set_placeholder_text(Some("New collection name"));
    create_name.set_hexpand(true);
    let create_btn = Button::with_label("Create Collection");
    create_grid.attach(&create_name, 0, 0, 1, 1);
    create_grid.attach(&create_btn, 1, 0, 1, 1);
    {
        let on_exec = on_exec.clone();
        let entry = create_name.clone();
        let dlg = dialog.clone();
        create_btn.connect_clicked(move |_| {
            let name = entry.text().trim().to_string();
            if !name.is_empty() {
                dlg.close();
                on_exec(format!(
                    "db.createCollection(\"{}\")",
                    escape_mql_string(&name)
                ));
            }
        });
    }
    outer.append(&section_label("Create Collection"));
    outer.append(&create_grid);

    // 2. Rename / Drop Collection
    let coll_grid = Grid::new();
    coll_grid.set_row_spacing(6);
    coll_grid.set_column_spacing(8);
    let target_coll = Entry::new();
    target_coll.set_placeholder_text(Some("Target collection"));
    target_coll.set_hexpand(true);
    let new_coll_name = Entry::new();
    new_coll_name.set_placeholder_text(Some("New name (for rename)"));
    new_coll_name.set_hexpand(true);
    let rename_btn = Button::with_label("Rename");
    let drop_coll_btn = Button::with_label("Drop Collection");
    drop_coll_btn.add_css_class("destructive-action");
    coll_grid.attach(&target_coll, 0, 0, 1, 1);
    coll_grid.attach(&drop_coll_btn, 1, 0, 1, 1);
    coll_grid.attach(&new_coll_name, 0, 1, 1, 1);
    coll_grid.attach(&rename_btn, 1, 1, 1, 1);

    {
        let on_exec = on_exec.clone();
        let t = target_coll.clone();
        let n = new_coll_name.clone();
        let dlg = dialog.clone();
        rename_btn.connect_clicked(move |_| {
            let old = t.text().trim().to_string();
            let new = n.text().trim().to_string();
            if !old.is_empty() && !new.is_empty() {
                dlg.close();
                on_exec(format!(
                    "db.\"{}\".renameCollection(\"{}\")",
                    escape_mql_string(&old),
                    escape_mql_string(&new)
                ));
            }
        });
    }
    {
        let on_exec = on_exec.clone();
        let t = target_coll.clone();
        let dlg = dialog.clone();
        let win = parent.clone();
        drop_coll_btn.connect_clicked(move |_| {
            let name = t.text().trim().to_string();
            if name.is_empty() {
                return;
            }
            let alert = AlertDialog::builder()
                .modal(true)
                .message(format!("Drop collection '{name}'?"))
                .detail(
                    "This permanently deletes the collection and all of its documents and indexes.",
                )
                .buttons(["Cancel", "Drop Collection"])
                .cancel_button(0)
                .default_button(0)
                .build();
            let on_exec = on_exec.clone();
            let dlg_c = dlg.clone();
            alert.choose(Some(&win), None::<&gtk::gio::Cancellable>, move |res| {
                if res == Ok(1) {
                    dlg_c.close();
                    on_exec(format!("db.\"{}\".drop()", escape_mql_string(&name)));
                }
            });
        });
    }
    outer.append(&section_label("Manage Collection"));
    outer.append(&coll_grid);

    // 3. Create / Drop Index
    let idx_grid = Grid::new();
    idx_grid.set_row_spacing(6);
    idx_grid.set_column_spacing(8);
    let idx_coll = Entry::new();
    idx_coll.set_placeholder_text(Some("Collection"));
    idx_coll.set_hexpand(true);
    let idx_keys = Entry::new();
    idx_keys.set_placeholder_text(Some("Keys JSON e.g. {\"email\": 1}"));
    idx_keys.set_hexpand(true);
    let idx_unique = CheckButton::with_label("Unique");
    let create_idx_btn = Button::with_label("Create Index");
    let idx_name = Entry::new();
    idx_name.set_placeholder_text(Some("Index name (for drop)"));
    idx_name.set_hexpand(true);
    let drop_idx_btn = Button::with_label("Drop Index");
    drop_idx_btn.add_css_class("destructive-action");

    idx_grid.attach(&idx_coll, 0, 0, 2, 1);
    idx_grid.attach(&idx_keys, 0, 1, 1, 1);
    idx_grid.attach(&idx_unique, 1, 1, 1, 1);
    idx_grid.attach(&create_idx_btn, 1, 2, 1, 1);
    idx_grid.attach(&idx_name, 0, 3, 1, 1);
    idx_grid.attach(&drop_idx_btn, 1, 3, 1, 1);

    {
        let on_exec = on_exec.clone();
        let c = idx_coll.clone();
        let k = idx_keys.clone();
        let u = idx_unique.clone();
        let dlg = dialog.clone();
        create_idx_btn.connect_clicked(move |_| {
            let coll = c.text().trim().to_string();
            let keys = k.text().trim().to_string();
            if !coll.is_empty() && !keys.is_empty() {
                dlg.close();
                let opts = if u.is_active() {
                    ", { \"unique\": true }"
                } else {
                    ""
                };
                on_exec(format!(
                    "db.\"{}\".createIndex({keys}{opts})",
                    escape_mql_string(&coll)
                ));
            }
        });
    }
    {
        let on_exec = on_exec.clone();
        let c = idx_coll.clone();
        let n = idx_name.clone();
        let dlg = dialog.clone();
        let win = parent.clone();
        drop_idx_btn.connect_clicked(move |_| {
            let coll = c.text().trim().to_string();
            let name = n.text().trim().to_string();
            if coll.is_empty() || name.is_empty() {
                return;
            }
            let alert = AlertDialog::builder()
                .modal(true)
                .message(format!("Drop index '{name}' on '{coll}'?"))
                .detail("This removes the index and may affect query performance.")
                .buttons(["Cancel", "Drop Index"])
                .cancel_button(0)
                .default_button(0)
                .build();
            let on_exec = on_exec.clone();
            let dlg_c = dlg.clone();
            alert.choose(Some(&win), None::<&gtk::gio::Cancellable>, move |res| {
                if res == Ok(1) {
                    dlg_c.close();
                    on_exec(format!(
                        "db.\"{}\".dropIndex(\"{}\")",
                        escape_mql_string(&coll),
                        escape_mql_string(&name)
                    ));
                }
            });
        });
    }
    outer.append(&section_label("Manage Indexes"));
    outer.append(&idx_grid);

    let close_btn = Button::with_label("Close");
    let dlg_close = dialog.clone();
    close_btn.connect_clicked(move |_| dlg_close.close());
    outer.append(&close_btn);

    dialog.set_child(Some(&outer));
    dialog.present();
}

fn section_label(text: &str) -> Label {
    let l = Label::new(Some(text));
    l.add_css_class("heading");
    l.set_xalign(0.0);
    l
}

fn escape_mql_string(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

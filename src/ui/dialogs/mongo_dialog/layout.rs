use gtk::prelude::*;
use gtk::{Box as GtkBox, DropDown, Entry, Grid, Label, Orientation, PasswordEntry};

fn make_label(text: &str) -> Label {
    let l = Label::new(Some(text));
    l.set_xalign(0.0);
    l.add_css_class("dim-label");
    l
}

#[allow(clippy::too_many_arguments)]
pub(super) fn attach_grid_rows(
    grid: &Grid,
    compact: bool,
    name_entry: &Entry,
    host_entry: &Entry,
    port_entry: &Entry,
    db_entry: &Entry,
    user_entry: &Entry,
    password_entry: &PasswordEntry,
    auth_source_entry: &Entry,
    ssl_dropdown: &DropDown,
    ca_row: &GtkBox,
    uri_entry: &Entry,
) {
    if compact {
        name_entry.set_hexpand(true);
        host_entry.set_hexpand(true);
        port_entry.set_width_chars(7);
        db_entry.set_hexpand(true);
        user_entry.set_hexpand(true);
        password_entry.set_hexpand(true);
        auth_source_entry.set_hexpand(true);
        ssl_dropdown.set_hexpand(true);
        uri_entry.set_hexpand(true);

        let host_port = GtkBox::new(Orientation::Horizontal, 6);
        host_port.append(host_entry);
        host_port.append(port_entry);
        host_port.set_hexpand(true);

        let user_auth = GtkBox::new(Orientation::Horizontal, 6);
        user_auth.append(user_entry);
        user_auth.append(auth_source_entry);
        user_auth.set_hexpand(true);

        let rows: [(&str, gtk::Widget); 8] = [
            ("Profile", name_entry.clone().upcast()),
            ("Host", host_port.upcast()),
            ("Database", db_entry.clone().upcast()),
            ("User", user_auth.upcast()),
            ("Password", password_entry.clone().upcast()),
            ("TLS Mode", ssl_dropdown.clone().upcast()),
            ("Root CA", ca_row.clone().upcast()),
            ("URI (opt.)", uri_entry.clone().upcast()),
        ];
        for (row, (label, field)) in rows.into_iter().enumerate() {
            grid.attach(&make_label(label), 0, row as i32, 1, 1);
            grid.attach(&field, 1, row as i32, 1, 1);
        }
    } else {
        let rows: [(&str, gtk::Widget); 10] = [
            ("Profile name", name_entry.clone().upcast()),
            ("Host", host_entry.clone().upcast()),
            ("Port", port_entry.clone().upcast()),
            ("Database", db_entry.clone().upcast()),
            ("User", user_entry.clone().upcast()),
            ("Auth source", auth_source_entry.clone().upcast()),
            ("Password", password_entry.clone().upcast()),
            ("TLS Mode", ssl_dropdown.clone().upcast()),
            ("Root CA", ca_row.clone().upcast()),
            ("URI override", uri_entry.clone().upcast()),
        ];
        for (row, (label, field)) in rows.into_iter().enumerate() {
            field.set_hexpand(true);
            grid.attach(&make_label(label), 0, row as i32, 1, 1);
            grid.attach(&field, 1, row as i32, 1, 1);
        }
    }
}

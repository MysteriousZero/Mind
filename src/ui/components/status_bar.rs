use gtk::prelude::*;
use gtk::{Align, Box as GtkBox, Button, Label, MenuButton, Orientation, Separator};

#[derive(Clone)]
pub struct TransactionControls {
    pub root: GtkBox,
    auto_button: Button,
    tx_badge: Label,
    commit_button: Button,
    rollback_button: Button,
}

impl TransactionControls {
    pub fn sync(&self, connected: bool, in_transaction: bool) {
        self.root.set_visible(connected);
        self.auto_button.set_visible(connected && !in_transaction);
        self.tx_badge.set_visible(connected && in_transaction);
        self.commit_button.set_visible(connected && in_transaction);
        self.rollback_button
            .set_visible(connected && in_transaction);
    }
}

pub struct StatusBarWidgets {
    pub root: GtkBox,
    pub status: Label,
    pub tx_controls: TransactionControls,
    pub connection_label: Label,
    pub connection_button: MenuButton,
}

pub fn build() -> StatusBarWidgets {
    let root = GtkBox::new(Orientation::Vertical, 0);

    let separator = Separator::new(Orientation::Horizontal);

    let row = GtkBox::new(Orientation::Horizontal, 8);
    row.set_margin_start(12);
    row.set_margin_end(12);
    row.set_margin_top(4);
    row.set_margin_bottom(4);

    let status = Label::new(Some("No database connected"));
    status.set_xalign(0.0);
    status.set_hexpand(true);
    status.set_ellipsize(gtk::pango::EllipsizeMode::End);
    status.add_css_class("dim-label");
    status.add_css_class("status-bar");

    let tx_root = GtkBox::new(Orientation::Horizontal, 4);
    tx_root.set_valign(Align::Center);
    tx_root.set_visible(false);

    let auto_button = Button::with_label("Auto-commit");
    auto_button.add_css_class("flat");
    auto_button.add_css_class("status-tx-btn");
    auto_button.add_css_class("dim-label");
    auto_button.set_tooltip_text(Some("Click to begin a manual transaction"));
    auto_button.set_action_name(Some("win.tx-begin"));

    let tx_badge = Label::new(Some("In Transaction"));
    tx_badge.add_css_class("plan-badge");
    tx_badge.add_css_class("plan-badge-warn");
    tx_badge.set_visible(false);

    let commit_button = Button::with_label("Commit");
    commit_button.add_css_class("flat");
    commit_button.add_css_class("status-tx-btn");
    commit_button.set_tooltip_text(Some("Commit current transaction"));
    commit_button.set_action_name(Some("win.tx-commit"));
    commit_button.set_visible(false);

    let rollback_button = Button::with_label("Rollback");
    rollback_button.add_css_class("flat");
    rollback_button.add_css_class("status-tx-btn");
    rollback_button.set_tooltip_text(Some("Roll back current transaction"));
    rollback_button.set_action_name(Some("win.tx-rollback"));
    rollback_button.set_visible(false);

    let tx_sep = Separator::new(Orientation::Vertical);

    tx_root.append(&auto_button);
    tx_root.append(&tx_badge);
    tx_root.append(&commit_button);
    tx_root.append(&rollback_button);
    tx_root.append(&tx_sep);

    let tx_controls = TransactionControls {
        root: tx_root.clone(),
        auto_button,
        tx_badge,
        commit_button,
        rollback_button,
    };

    let connection_label = Label::new(Some("No connection"));
    connection_label.add_css_class("status-bar");
    connection_label.add_css_class("dim-label");
    connection_label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    connection_label.set_max_width_chars(32);

    let connection_button = MenuButton::new();
    connection_button.set_has_frame(false);
    connection_button.add_css_class("flat");
    connection_button.add_css_class("connection-switcher-btn");
    connection_button.set_halign(Align::End);
    connection_button.set_tooltip_text(Some("Switch or manage connections (Ctrl+Shift+O)"));
    connection_button.set_child(Some(&connection_label));

    row.append(&status);
    row.append(&tx_root);
    row.append(&connection_button);

    root.append(&separator);
    root.append(&row);

    StatusBarWidgets {
        root,
        status,
        tx_controls,
        connection_label,
        connection_button,
    }
}

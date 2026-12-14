use gtk::prelude::*;
use gtk::{Box as GtkBox, Label, MenuButton, Orientation, Paned};

use crate::ui::components::status_bar::{self, TransactionControls};
use crate::ui::panels::editor::{self, EditorPanel};
use crate::ui::panels::results::{self, ResultsPanel};
use crate::ui::panels::schema_browser::{self, SchemaBrowserPanel};

pub struct WorkspaceWidgets {
    pub root: GtkBox,
    pub status: Label,
    pub tx_controls: TransactionControls,
    pub connection_label: Label,
    pub connection_button: MenuButton,
    pub editor_panel: EditorPanel,
    pub results_panel: ResultsPanel,
    pub schema_panel: SchemaBrowserPanel,
}

pub fn build() -> WorkspaceWidgets {
    let root = GtkBox::new(Orientation::Vertical, 0);

    let editor_panel = editor::build();
    let results_panel = results::build();
    let schema_panel = schema_browser::build();
    let status_bar = status_bar::build();

    results_panel.root.set_visible(false);

    // Editor and results split.
    let vertical_paned = Paned::new(Orientation::Vertical);

    vertical_paned.set_start_child(Some(&editor_panel.root));
    vertical_paned.set_end_child(Some(&results_panel.root));

    vertical_paned.set_resize_start_child(true);
    vertical_paned.set_resize_end_child(true);

    vertical_paned.set_shrink_start_child(false);
    vertical_paned.set_shrink_end_child(false);

    vertical_paned.set_position(450);
    vertical_paned.set_vexpand(true);
    vertical_paned.set_hexpand(true);

    // Schema browser and main workspace split.
    let horizontal_paned = Paned::new(Orientation::Horizontal);

    horizontal_paned.set_start_child(Some(&schema_panel.root));
    horizontal_paned.set_end_child(Some(&vertical_paned));

    horizontal_paned.set_resize_start_child(false);
    horizontal_paned.set_resize_end_child(true);

    horizontal_paned.set_shrink_start_child(false);
    horizontal_paned.set_shrink_end_child(false);

    horizontal_paned.set_position(260);
    horizontal_paned.set_vexpand(true);
    horizontal_paned.set_hexpand(true);

    root.add_css_class("workspace-zoom");
    root.append(&horizontal_paned);
    root.append(&status_bar.root);

    WorkspaceWidgets {
        root,
        status: status_bar.status,
        tx_controls: status_bar.tx_controls,
        connection_label: status_bar.connection_label,
        connection_button: status_bar.connection_button,
        editor_panel,
        results_panel,
        schema_panel,
    }
}

use crate::app::state::AppState;
use crate::ui::components::icon;
use gtk::prelude::*;
use gtk::{Application, ApplicationWindow};

pub fn build(application: &Application) {
    let window = ApplicationWindow::builder()
        .application(application)
        .title("Mind")
        .default_width(1280)
        .default_height(640)
        .build();

    // Export the shared menubar only under X11 (KDE Global Menu via GDK_BACKEND=x11);
    // keep native Wayland free of any in-window menubar.
    let is_x11 = gtk::gdk::Display::default().is_some_and(|display| display.backend().is_x11());
    window.set_show_menubar(is_x11);

    // Register application CSS once at startup.
    crate::ui::styles::install();

    // Build header component sharing the application's GMenuModel.
    let menubar = application.menubar();
    let header_widgets =
        crate::ui::components::header_bar::build(menubar.as_ref(), Some(application));
    let theme_button = header_widgets.theme_button.clone();
    let schema_button = header_widgets.schema_button.clone();
    let results_button = header_widgets.results_button.clone();

    window.set_titlebar(Some(&header_widgets.header));

    // Application state
    let state = AppState::new();

    {
        let theme = state.theme.borrow();

        if theme.is_dark() {
            theme_button.set_child(Some(&icon::image("moon")));
            crate::ui::components::header_bar::set_button_tooltip_and_label(
                &theme_button,
                "Switch to light mode",
            );
        } else {
            theme_button.set_child(Some(&icon::image("sun")));
            crate::ui::components::header_bar::set_button_tooltip_and_label(
                &theme_button,
                "Switch to dark mode",
            );
        }
    }

    // Workspace
    let workspace = crate::ui::layout::workspace::build();

    // Install all window action handlers outside main_window.rs.
    crate::app::actions::install_all(crate::app::actions::InstallActionsContext {
        window: &window,
        state: &state,
        tx_controls: &workspace.tx_controls,
        connection_label: &workspace.connection_label,
        connection_button: &workspace.connection_button,
        status: &workspace.status,
        editor_panel: &workspace.editor_panel,
        results_panel: &workspace.results_panel,
        schema_panel: &workspace.schema_panel,
        schema_button: &schema_button,
        results_button: &results_button,
        theme_button: &theme_button,
        view_menu: header_widgets.view_menu.as_ref(),
    });

    window.set_child(Some(&workspace.root));
    window.present();

    if !state.store_open_errors.is_empty() {
        let dialog = gtk::AlertDialog::builder()
            .message("Local Storage Unavailable")
            .detail(format!(
                "Mind could not open its local workspace database, so saved connections, query history, and editor recovery will not persist in this session.\n\n{}",
                state.store_open_errors.join("\n")
            ))
            .modal(true)
            .build();
        dialog.show(Some(&window));
    }
}

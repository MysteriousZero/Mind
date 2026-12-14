use crate::app::state::AppState;
use crate::ui::components::icon;
use gtk::prelude::*;
use gtk::{Application, ApplicationWindow};

pub fn build(application: &Application) {
    let window = ApplicationWindow::builder()
        .application(application)
        .title("Mind")
        .default_width(1200)
        .default_height(800)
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
            theme_button.set_tooltip_text(Some("Switch to light mode"));
        } else {
            theme_button.set_child(Some(&icon::image("sun")));
            theme_button.set_tooltip_text(Some("Switch to dark mode"));
        }
    }

    // Workspace
    let workspace = crate::ui::layout::workspace::build();

    // Install all window action handlers outside main_window.rs.
    crate::app::actions::install_all(
        &window,
        &state,
        &workspace.tx_controls,
        &workspace.connection_label,
        &workspace.connection_button,
        &workspace.status,
        &workspace.editor_panel,
        &workspace.results_panel,
        &workspace.schema_panel,
        &schema_button,
        &results_button,
        &theme_button,
        header_widgets.view_menu.as_ref(),
    );

    window.set_child(Some(&workspace.root));
    window.present();
}

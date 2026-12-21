pub mod actions;
pub mod menu;
pub mod preferences;
pub mod shortcuts;
mod shortcuts_accel;
pub mod state;

use gtk::Application;
use gtk::prelude::*;

pub const APP_ID: &str = "dev.samsterzero.mind";

pub fn run() {
    let application = Application::builder().application_id(APP_ID).build();

    application.connect_startup(|application| {
        if let Some(display) = gtk::gdk::Display::default() {
            let icon_theme = gtk::IconTheme::for_display(&display);
            icon_theme.add_resource_path("/dev/samsterzero/mind/icons");
        }
        gtk::Window::set_default_icon_name(APP_ID);
        menu::install_app_menu(application);
    });

    application.connect_activate(|application| {
        crate::ui::layout::main_window::build(application);
    });

    application.run();
}

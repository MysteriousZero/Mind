pub mod actions;
pub mod menu;
pub mod preferences;
pub mod shortcuts;
pub mod state;

use gtk::Application;
use gtk::prelude::*;

const APP_ID: &str = "dev.samsterzero.mind";

pub fn run() {
    let application = Application::builder().application_id(APP_ID).build();

    application.connect_startup(|application| {
        menu::install_app_menu(application);
    });

    application.connect_activate(|application| {
        crate::ui::layout::main_window::build(application);
    });

    application.run();
}

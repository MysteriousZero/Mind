mod app;
use mind::db;
use mind::services;
mod ui;

fn main() {
    gtk::gio::resources_register_include!("mind-icons.gresource")
        .expect("Failed to register Mind icon resources");
    if let Some(display) = gtk::gdk::Display::default() {
        let icon_theme = gtk::IconTheme::for_display(&display);
        icon_theme.add_resource_path("/dev/samsterzero/mind/icons");
    }
    app::run();
}

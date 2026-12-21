#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
use mind::db;
use mind::services;
mod ui;

#[cfg(target_os = "windows")]
fn configure_windows_gtk_env() {
    let Ok(exe_path) = std::env::current_exe() else {
        return;
    };
    let Some(exe_dir) = exe_path.parent() else {
        return;
    };
    let gtk_root = exe_dir.join("gtk");
    if !gtk_root.is_dir() {
        return;
    }

    // SAFETY: Called at the very start of main() before any threads or GTK calls.
    unsafe {
        if std::env::var_os("GTK_DATA_PREFIX").is_none() {
            std::env::set_var("GTK_DATA_PREFIX", &gtk_root);
        }
        if std::env::var_os("GTK_EXE_PREFIX").is_none() {
            std::env::set_var("GTK_EXE_PREFIX", &gtk_root);
        }
        let schemas = gtk_root.join("share").join("glib-2.0").join("schemas");
        if schemas.is_dir() && std::env::var_os("GSETTINGS_SCHEMA_DIR").is_none() {
            std::env::set_var("GSETTINGS_SCHEMA_DIR", schemas);
        }
        let loaders_cache = gtk_root
            .join("lib")
            .join("gdk-pixbuf-2.0")
            .join("2.10.0")
            .join("loaders.cache");
        if loaders_cache.is_file() && std::env::var_os("GDK_PIXBUF_MODULE_FILE").is_none() {
            std::env::set_var("GDK_PIXBUF_MODULE_FILE", loaders_cache);
        }
    }
}

fn main() {
    #[cfg(target_os = "windows")]
    configure_windows_gtk_env();

    gtk::gio::resources_register_include!("mind-icons.gresource")
        .expect("Failed to register Mind icon resources");
    app::run();
}

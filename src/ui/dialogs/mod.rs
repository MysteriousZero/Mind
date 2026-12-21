pub mod bind_params_dialog;
pub mod connect_dialog;
mod connect_dialog_actions;
mod connect_dialog_tabs;
pub mod csv_import_dialog;
mod csv_import_preview;
pub mod database_dialog;
pub mod export_dialog;
pub mod insert_row_dialog;
pub mod mongo_dialog;
pub mod mongo_manage_dialog;
pub mod mysql_dialog;
pub mod open_dialog;
mod open_dialog_format;
pub mod postgres_dialog;
pub mod profile_dialog;
pub mod save_query_dialog;

pub fn is_dialog_cancelled(error: &gtk::glib::Error) -> bool {
    error.matches(gtk::DialogError::Dismissed) || error.matches(gtk::gio::IOErrorEnum::Cancelled)
}

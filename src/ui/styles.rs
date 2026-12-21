use gtk::CssProvider;
use gtk::gdk::Display;

const APP_CSS: &str = include_str!("styles.css");

pub fn install() {
    let css_provider = CssProvider::new();
    css_provider.load_from_string(APP_CSS);

    if let Some(display) = Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &css_provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

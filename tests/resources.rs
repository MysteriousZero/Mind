use gtk::{gio, glib};

#[test]
fn application_icon_is_bundled_at_its_theme_lookup_path() {
    let bundle = include_bytes!(concat!(env!("OUT_DIR"), "/mind-icons.gresource"));
    let resource = gio::Resource::from_data(&glib::Bytes::from_static(bundle))
        .expect("read compiled icon resource");

    let icon = resource
        .lookup_data(
            "/dev/samsterzero/mind/icons/scalable/apps/dev.samsterzero.mind.svg",
            gio::ResourceLookupFlags::NONE,
        )
        .expect("app icon is available under scalable/apps");
    let expected = include_bytes!("../data/icons/hicolor/scalable/apps/dev.samsterzero.mind.svg");
    assert_eq!(icon.as_ref(), expected.as_slice());
}
